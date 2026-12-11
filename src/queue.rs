use std::{collections::{HashMap, HashSet, VecDeque}};
use caramel::ns::format::prettify_name;
use itertools::Itertools;
use log::warn;
use lazy_static::lazy_static;
use regex::Regex;

use serde::{Deserialize, Serialize};
use serenity::all::{
    CacheHttp, ChannelId, Context, CreateActionRow, CreateEmbed, EditMessage, Mentionable, MessageId, RoleId, Timestamp, UserId
};

use sqlx::{Row, prelude::FromRow, types::Json};

use crate::embeds::create_queue_embed;
use vanille_models::{report::ReportEntry, user_data::UserData};

#[derive(Debug, Default)]
pub struct Filter {
    pub regions: Vec<String>,
    pub regexes: Vec<Regex>,
}

impl Filter {
    pub fn matches(&self, region: &str) -> bool {
        !self.regions.iter().any(|v| v == region)
    }
}

#[derive(Debug)]
pub struct Nation {
    pub name: String,
    pub region: String,
    pub event: String,
    pub queue_time: Timestamp,
}

#[derive(Debug, Default)]
struct QueueImpl {
    nations: VecDeque<Nation>,
    dedup: HashSet<String>,
}

#[derive(Debug)]
pub struct QueueMessageUpdate {
    embed: CreateEmbed,
    components: Vec<CreateActionRow>,
    channel: ChannelId,
    message: MessageId,
}

impl QueueMessageUpdate {
    pub async fn execute(self, ctx: Context) {
        match ctx.http().get_message(self.channel, self.message).await {
            Ok(mut message) => { 
                if let Err(err) = message.edit(
        ctx.http(), EditMessage::new().embed(self.embed).components(self.components)
                ).await {
                    warn!("Failed to update queue message: {}", err);
                }
            },
            Err(err) => {
                warn!("Failed to fetch queue message: {}", err);
            }
        }
    }
}

pub const QUEUE_TELEGRAM_BUFFER: i64 = 5; // 5 seconds past normal telegram cooldown
const REMINDER_COOLDOWN: i64 = 6 * 3600; // Four hours at least between each reminder ping.

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct InactivityPingSettings {
    pub thresholds: Option<(u64, u64)>,
    pub ping_channel: Option<ChannelId>,
    pub ping_role: Option<RoleId>,
}

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct QueueSettings {
    pub inactivity_pings: InactivityPingSettings,
    pub mark_unread: Option<usize>,
    pub hide_nation_count: bool,
}

#[derive(Debug, FromRow)]
pub struct Queue {
    pub channel: ChannelId,
    pub message: MessageId,
    pub region: String,
    pub filter: Filter,
    pub size: usize,
    pub settings: Json<QueueSettings>,
    #[sqlx(skip)]
    queue: QueueImpl,
    #[sqlx(skip)]
    last_update: Timestamp,
    #[sqlx(skip)]
    last_telegram: Option<(Timestamp, UserId)>,
    #[sqlx(skip)]
    last_reminder: Timestamp,
    #[sqlx(skip)]
    recently_marked_unread: bool,
    #[sqlx(skip)]
    pub leaders: Vec<(UserId, usize)>
}

lazy_static! {
    static ref NUMBER_RE: Regex = Regex::new(r#"^[0-9a-z_-]+[0-9]+$"#).unwrap();
    static ref ROMAN_RE: Regex = Regex::new(r#"^[0-9a-z_-]+_m{0,4}(cm|cd|d?c{0,3})(xc|xl|l?x{0,3})(ix|iv|v?i{0,3})$"#).unwrap();
}

impl Queue {
    pub fn new(
        channel: ChannelId,
        message: MessageId,
        region: String,
        filter: Filter,
        size: usize,
    ) -> Self {
        Self {
            channel,
            message,
            region,
            filter,
            size,
            settings: Json(QueueSettings::default()),
            queue: QueueImpl::default(),
            last_update: Timestamp::now(),
            last_telegram: None,
            last_reminder: Timestamp::now(),
            recently_marked_unread: false,
            leaders: Vec::new()
        }
    }

    pub fn amount_in_queue(&self) -> usize {
        self.queue.nations.len()
    }

    pub fn last_updated(&self) -> Timestamp {
        self.last_update
    }

    pub fn last_telegram_sent(&self) -> Option<(Timestamp, UserId)> {
        self.last_telegram
    }

    pub fn add(&mut self, nation: Nation) -> bool {
        if self.queue.dedup.insert(nation.name.clone()) {
            self.queue.nations.push_back(nation);

            if self.queue.nations.len() > self.size {
                if let Some(old_nation) = self.queue.nations.pop_front() {
                    self.queue.dedup.remove(&old_nation.name);
                }
            }

            self.last_update = Timestamp::now();

            true
        } else {
            false
        }
    }

    pub async fn pull(
        &mut self, data: &UserData, mut limit: usize, sessions: Vec<UserId>, pool: &sqlx::PgPool
    ) -> (Vec<Nation>, Vec<String>, Option<QueueMessageUpdate>) {
        if self.queue.nations.is_empty() { return (vec![], vec![], None); }

        let mut indexes: Vec<usize> = Vec::new();
        let mut pos: usize = self.queue.nations.len() - 1;

        let mut eligible_templates: Option<Vec<String>> = None;

        while limit > 0 {
            if let Some(nation) = self.queue.nations.get(pos) {
                if let Some(el_templates) = &mut eligible_templates {
                    let intersection: Vec<String> = match nation.event.as_str() {
                        "newfound" => Some(&data.newfounds),
                        "refound" => Some(&data.refounds),
                        _ => None,
                    }.and_then(
                        |v| Some(v.iter().filter(
                            |v| el_templates.contains(v)
                        ).cloned().collect())
                    ).unwrap_or(vec![]);

                    if !intersection.is_empty() {
                        eligible_templates = Some(intersection);
                        limit -= 1;
                        indexes.push(pos);
                    }
                } else {
                    eligible_templates = match nation.event.as_str() {
                        "newfound" => Some(&data.newfounds),
                        "refound" => Some(&data.refounds),
                        _ => None,
                    }.cloned();

                    if !eligible_templates.as_ref().and_then(|v| Some(v.is_empty())).unwrap_or(true) {
                        limit -= 1;
                        indexes.push(pos);
                    }
                }
            }

            if pos == 0 { break; }
            pos -= 1;
        }

        let (nations, templates) = (indexes.into_iter().sorted().rev().flat_map(|index| {
            if let Some(nation) = self.queue.nations.remove(index) {
                self.queue.dedup.remove(&nation.name);
                Some(nation)
            } else {
                None
            }
        }).collect::<Vec<_>>(), eligible_templates.unwrap_or(vec![]));

        let update = if !nations.is_empty() {
            self.last_telegram = Some((Timestamp::now(), UserId::new(data.user_id)));
            if let Ok(leaders) = ReportEntry::get_queue_leaders(pool, &[self.channel.get() as i64]).await {
                self.leaders = leaders;
            }

            if self.queue.nations.len() == 0 {
                self.recently_marked_unread = false;
            }

            Some(self.generate_queue_update(sessions, &self.leaders))
        } else {
            None
        };

        (nations, templates, update)
    }

    pub async fn query(
        pool: &sqlx::PgPool,
    ) -> Result<HashMap<ChannelId, Queue>, sqlx::Error> {
        let vec = sqlx::query(
       "SELECT channel_id, message_id, region, size, excluded_regions, 
            fill_threshold, time_threshold, ping_channel, ping_role, regex_filters FROM queues"
        ).fetch_all(pool).await?;

        let mut map = HashMap::new();
        for value in vec {
            let channel = ChannelId::new(value.get::<i64, &str>("channel_id") as u64);
            let regexes = value.get::<Vec<String>, &str>("regex_filters").into_iter().filter_map(|v| Regex::new(&v).ok()).collect();
            map.insert(
                channel,
                Queue {
                    channel,
                    message: MessageId::new(value.get::<i64, &str>("message_id") as u64),
                    region: value.get::<String, &str>("region"),
                    filter: Filter { 
                        regions: value.get::<Vec<String>, &str>("excluded_regions"),
                        regexes
                    },
                    size: value.get::<i64, &str>("size") as usize,
                    settings: value.try_get::<Json<QueueSettings>, &str>("settings").unwrap_or_default(),
                    queue: QueueImpl::default(),
                    last_update: Timestamp::now(),
                    last_telegram: None,
                    last_reminder: Timestamp::now(),
                    recently_marked_unread: false,
                    leaders: ReportEntry::get_queue_leaders(pool, &[channel.get() as i64]).await?
                }
            );
        }

        Ok(map)
    }

    pub async fn insert(
        &self,
        pool: &sqlx::PgPool
    ) {
        let result = sqlx::query(
           "INSERT INTO queues (channel_id, message_id, region, size, excluded_regions, regex_filters, settings)
                VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (channel_id) DO UPDATE
                SET message_id = EXCLUDED.message_id,
                region = EXCLUDED.region,
                size = EXCLUDED.size,
                excluded_regions = EXCLUDED.excluded_regions,
                regex_filters = EXCLUDED.regex_filters,
                settings = EXCLUDED.settings"
            ).bind(self.channel.get() as i64)
            .bind(self.message.get() as i64)
            .bind(&self.region)
            .bind(self.size as i64)
            .bind(&self.filter.regions)
            .bind(self.filter.regexes.iter().map(|v| v.as_str()).collect::<Vec<_>>())
            .bind(&self.settings)
            .execute(pool).await;

        if result.is_err() {
            warn!("Failed to save queue '{:?}' to Postgres database - {:?}", self, result);
        }
    }

    pub async fn remove(
        &self,
        pool: &sqlx::PgPool
    ) {
        let result = sqlx::query(
           "DELETE FROM queues WHERE channel_id = $1"
            ).bind(self.channel.get() as i64)
            .execute(pool).await;

        if result.is_err() {
            warn!("Failed to delete queue '{:?}' from Postgres database - {:?}", self, result);
        }
    }

    pub fn generate_queue_update(&self, sessions: Vec<UserId>, leaders: &Vec<(UserId, usize)>) -> QueueMessageUpdate {
        let (embed, components) = create_queue_embed(self, sessions, leaders);
        QueueMessageUpdate { embed, components, channel: self.channel, message: self.message }
    }

    pub fn add_to_queue(
        &mut self,
        nation: &str,
        event: &str,
        region: &str,
        sessions: Vec<UserId>,
    ) -> Option<QueueMessageUpdate> {
        if region == self.region 
        || !self.filter.matches(region) {
            return None;
        }

        if NUMBER_RE.is_match(nation)
        || ROMAN_RE.is_match(nation) {
            return None;
        }

        for filter in &self.filter.regexes {
            if filter.is_match(nation) {
                return None;
            }
        }

        if self.add(
            Nation { 
                name: nation.to_owned(), region: region.to_owned(), 
                event: event.to_owned(), queue_time: Timestamp::now() 
            }
        ) {
            Some(self.generate_queue_update(sessions, &self.leaders))
        } else {
            None
        }
    }

    pub fn make_reminder_if_needed(&mut self) -> Option<(ChannelId, String)> {
        let Some((fill_threshold, time_threshold)) = self.settings.inactivity_pings.thresholds else {
            return None;
        };

        let Some(channel) = self.settings.inactivity_pings.ping_channel else {
            return None;
        };

        let Some(role) = self.settings.inactivity_pings.ping_role else {
            return None;
        };

        let now = Timestamp::now();
        let time_since_last_reminder = now.timestamp() - self.last_reminder.timestamp();
        let time_since_last_telegram = now.timestamp() - self.last_telegram.unwrap_or(
            (Timestamp::now(), UserId::default())
        ).0.timestamp();

        if time_since_last_reminder < REMINDER_COOLDOWN
        || time_since_last_telegram < (time_threshold * 60) as i64
        || self.queue.nations.len() < fill_threshold as usize {
            return None;
        }

        self.last_reminder = now;

        Some((
            channel,
            format!(
                "{} - it's been over {} minutes since someone sent a telegram and the {} queue is over {} nations, time to recruit!",
                role.mention(),
                time_threshold,
                prettify_name(&self.region),
                fill_threshold
            )
        ))
    }

    pub fn mark_unread_if_needed(&mut self) -> Option<(ChannelId, String)> {
        if self.recently_marked_unread {
            return None;
        }

        match self.settings.mark_unread {
            None => return None,
            Some(value) => if self.amount_in_queue() < value { return None; },
        }

        self.recently_marked_unread = true;

        Some((
            self.channel,
            "Recruiters needed!".to_string()
        ))
    }
}
