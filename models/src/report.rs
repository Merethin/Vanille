use std::{collections::HashMap, time::{SystemTime, UNIX_EPOCH}};

use log::warn;
use serde::{Serialize, Deserialize};
use serenity::all::{ChannelId, Timestamp, User, UserId};
use sqlx::{FromRow, Row};

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct ReportEntry {
    pub name: String,
    pub event: String,
    pub origin: String,
    #[serde(skip_serializing)]
    #[sqlx(try_from = "i64")]
    pub queue: u64,
    pub queue_time: i64,
    #[sqlx(try_from = "i64")]
    pub recruiter: u64,
    pub sender: String,
    pub template: String,
    pub sent_time: i64,
    pub moved: bool,
    pub moved_time: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, FromRow)]
pub struct TemplateStatsRow {
    pub sender: String,
    pub template: String,
    pub event: String,
    pub total_sent: i64,
    pub total_recruited: i64,
}

#[derive(Debug, Default)]
pub struct TemplateStats {
    pub sender: String,
    pub template: String,
    pub total_sent: i64,
    pub total_recruited: i64,
    pub sent_newfounds: i64,
    pub recruited_newfounds: i64,
    pub sent_refounds: i64,
    pub recruited_refounds: i64,
}

impl ReportEntry {
    pub fn new(
        name: String,
        event: String,
        origin: String,
        queue: ChannelId,
        queue_time: Timestamp,
        recruiter: UserId,
        sender: String,
        template: String,
        sent_time: Timestamp,
    ) -> Self {
        Self {
            name,
            event,
            origin,
            queue: queue.get(),
            queue_time: queue_time.unix_timestamp(),
            recruiter: recruiter.get(),
            sender,
            template,
            sent_time: sent_time.unix_timestamp(),
            moved: false,
            moved_time: None
        }
    }

    pub async fn insert(&self, pool: &sqlx::PgPool) {
        let result = sqlx::query(
           "INSERT INTO delivery_reports (name, event, origin, queue, queue_time, recruiter, sender, template, sent_time)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"
            ).bind(&self.name)
            .bind(&self.event)
            .bind(&self.origin)
            .bind(self.queue as i64)
            .bind(self.queue_time)
            .bind(self.recruiter as i64)
            .bind(&self.sender)
            .bind(&self.template)
            .bind(self.sent_time)
            .execute(pool).await;

        if result.is_err() {
            warn!("Failed to save delivery report '{:?}' to Postgres database - {:?}", self, result);
        }
    }

    pub async fn count_by_nation(
        pool: &sqlx::PgPool,
        queues: &[i64],
        range: Option<(u64, u64)>
    ) -> Result<Vec<(String, usize)>, sqlx::Error> {
        let rows = if let Some((start, end)) = range {
            sqlx::query(
            "SELECT sender, COUNT(*) AS sender_count FROM delivery_reports
                WHERE queue = ANY($1) AND sent_time BETWEEN $2 AND $3
                GROUP BY sender ORDER BY sender_count DESC"
            )
            .bind(queues)
            .bind(start as i64)
            .bind(end as i64)   
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query(
        "SELECT sender, COUNT(*) AS sender_count FROM delivery_reports
            WHERE queue = ANY($1) GROUP BY sender ORDER BY sender_count DESC"
            )
            .bind(queues)
            .fetch_all(pool)
            .await?
        };

        Ok(rows.iter().map(
            |row| (
                row.get::<String, &str>("sender"),
                row.get::<i64, &str>("sender_count") as usize,
            )
        ).collect())
    }

    pub async fn count_by_user(
        pool: &sqlx::PgPool,
        queues: &[i64],
        range: Option<(u64, u64)>
    ) -> Result<Vec<(UserId, usize)>, sqlx::Error> {
        let rows = if let Some((start, end)) = range {
            sqlx::query(
            "SELECT recruiter, COUNT(*) AS rec_count FROM delivery_reports
                WHERE queue = ANY($1) AND sent_time BETWEEN $2 AND $3
                GROUP BY recruiter ORDER BY rec_count DESC"
            )
            .bind(queues)
            .bind(start as i64)
            .bind(end as i64)   
            .fetch_all(pool)
            .await?
        } else {
            sqlx::query(
        "SELECT recruiter, COUNT(*) AS rec_count FROM delivery_reports
            WHERE queue = ANY($1) GROUP BY recruiter ORDER BY rec_count DESC"
            )
            .bind(queues)
            .fetch_all(pool)
            .await?
        };

        Ok(rows.iter().map(
            |row| (
                UserId::new(row.get::<i64, &str>("recruiter") as u64),
                row.get::<i64, &str>("rec_count") as usize,
            )
        ).collect())
    }

    pub async fn get_queue_leaders(
        pool: &sqlx::PgPool,
        queues: &[i64],
    ) -> Result<Vec<(UserId, usize)>, sqlx::Error> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("System time before epoch").as_secs();

        Self::count_by_user(
            pool, queues, Some((now - 86400, now))
        ).await
    }

    pub async fn query(
        pool: &sqlx::PgPool,
        queue: ChannelId,
        range: Option<(u64, u64)>
    ) -> Result<Vec<ReportEntry>, sqlx::Error> {
        if let Some((start, end)) = range {
            sqlx::query_as(
        "SELECT name, event, origin, queue, queue_time, recruiter, sender, template, sent_time, moved, moved_time
                FROM delivery_reports WHERE queue = $1 AND sent_time BETWEEN $2 AND $3"
            ).bind(queue.get() as i64)
            .bind(start as i64)
            .bind(end as i64)
            .fetch_all(pool).await
        } else {
            sqlx::query_as(
        "SELECT name, event, origin, queue, queue_time, recruiter, sender, template, sent_time, moved, moved_time
                FROM delivery_reports WHERE queue = $1"
            ).bind(queue.get() as i64).fetch_all(pool).await
        }
    }

    pub async fn query_by_user(
        pool: &sqlx::PgPool,
        queue: ChannelId,
        user: UserId,
        range: (u64, u64)
    ) -> Result<Vec<ReportEntry>, sqlx::Error> {
        sqlx::query_as(
    "SELECT name, event, origin, queue, queue_time, recruiter, sender, template, sent_time, moved, moved_time
            FROM delivery_reports WHERE queue = $1 AND sent_time BETWEEN $2 AND $3 AND recruiter = $4"
        ).bind(queue.get() as i64)
        .bind(range.0 as i64)
        .bind(range.1 as i64)
        .bind(user.get() as i64)
        .fetch_all(pool).await
    }
    
    pub async fn mark_move(
        pool: &sqlx::PgPool,
        queue: ChannelId,
        nation: &String,
        move_time: u64,
    ) {
        let result = sqlx::query(
        "WITH latest AS (
                SELECT id
                FROM delivery_reports
                WHERE queue = $1 AND name = $2
                ORDER BY sent_time DESC LIMIT 1
            ) UPDATE delivery_reports
            SET moved = TRUE, moved_time = $3 FROM latest 
            WHERE delivery_reports.id = latest.id 
            AND delivery_reports.moved = FALSE"
        )
        .bind(queue.get() as i64)
        .bind(nation)
        .bind(move_time as i64)   
        .execute(pool)
        .await;

        if result.is_err() {
            warn!("Failed to mark move for nation '{}', queue {} in Postgres database - {:?}", nation, queue.get(), result);
        }
    }

    async fn query_template_stat_rows(
        pool: &sqlx::PgPool,
        queue: ChannelId,
        template: Option<String>
    ) -> Result<Vec<TemplateStatsRow>, sqlx::Error> {
        if let Some(template) = template {
            sqlx::query_as(
                "SELECT sender, template, event, COUNT(*) as total_sent, COUNT(moved_time) as total_recruited 
                FROM delivery_reports WHERE queue = $1 AND template = $2 GROUP BY sender, template, event"
            ).bind(queue.get() as i64)
            .bind(template)
            .fetch_all(pool).await
        } else {
            sqlx::query_as(
            "SELECT sender, template, event, COUNT(*) as total_sent, COUNT(moved_time) as total_recruited 
                FROM delivery_reports WHERE queue = $1 GROUP BY sender, template, event"
            ).bind(queue.get() as i64).fetch_all(pool).await
        }
    }

    pub async fn query_template_stats(
        pool: &sqlx::PgPool,
        queue: ChannelId,
        template: Option<String>
    ) -> Result<Vec<TemplateStats>, sqlx::Error> {
        let rows = Self::query_template_stat_rows(pool, queue, template).await?;

        let mut map: HashMap<(String, String), TemplateStats> = HashMap::new();

        for item in rows {
            let key = (item.sender.clone(), item.template.clone());
            let stats = map.entry(key).or_default();

            stats.sender = item.sender;
            stats.template = item.template;
            stats.total_sent += item.total_sent;
            stats.total_recruited += item.total_recruited;
            
            if item.event == "newfound" {
                stats.sent_newfounds = item.total_sent;
                stats.recruited_newfounds = item.total_recruited;
            } else if item.event == "refound" {
                stats.sent_refounds = item.total_sent;
                stats.recruited_refounds = item.total_recruited;
            }
        }

        Ok(map.into_values().collect())
    }
}
