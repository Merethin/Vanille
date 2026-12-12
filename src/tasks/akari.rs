use std::process::exit;
use serenity::all::Context;
use futures::future;
use log::{error, warn};
use regex::Regex;
use lazy_static::lazy_static;

use caramel::akari;

use crate::{bot::Data, filter::AutomaticPuppetFilter};
use vanille_models::report::ReportEntry;

lazy_static! {
    static ref NUMBER_RE: Regex = Regex::new(r#"^[0-9a-z_-]+[0-9]+$"#).unwrap();
    static ref ROMAN_RE: Regex = Regex::new(r#"^[0-9a-z_-]+_m{0,4}(cm|cd|d?c{0,3})(xc|xl|l?x{0,3})(ix|iv|v?i{0,3})$"#).unwrap();
}

pub async fn akari_task(ctx: Context, data: Data) {
    let mut consumer = akari::create_consumer(
        &data.inner.channel, &data.inner.config.input.exchange_name, Some(vec!["nfound", "nrefound", "move"])
    ).await.unwrap_or_else(|err| {
        error!("Failed to create Akari consumer: {}", err);
        exit(1);
    });

    let mut filter = AutomaticPuppetFilter::new();

    while let Some(event) = akari::consume(&mut consumer).await {
        match event.category.as_str() {
            "nfound" | "nrefound" => {
                let nation = event.actor.expect(&format!("{} event doesn't have a nation", event.category));
                let region = event.origin.expect(&format!("{} event doesn't have a region", event.category));

                if NUMBER_RE.is_match(&nation)
                || ROMAN_RE.is_match(&nation) {
                    warn!("Nation '{}' skipped globally: matches numbered puppet filter", nation);
                    continue;
                }

                if let Some(substring) = filter.check(&nation) {
                    warn!("Nation '{}' skipped globally: substring '{}' is shared by other nations", nation, substring);
                    continue;
                }

                let sessions = data.inner.sessions.lock().await.values().map(|s| {
                    (s.queue, s.user)
                }).collect::<Vec<_>>();

                let queue_updates = {
                    let mut queues = data.inner.queues.lock().await;

                    queues.values_mut().flat_map(|queue| {
                        queue.add_to_queue(&nation, match event.category.as_str() {
                            "nfound" => "newfound",
                            "nrefound" => "refound",
                            _ => unreachable!(),
                        }, &region, sessions.iter().filter_map(|v| if v.0 == queue.channel { Some(v.1)} else { None }).collect())
                    }).collect::<Vec<_>>()
                };

                future::join_all(queue_updates.into_iter().map(async |update| {
                    update.execute(ctx.clone()).await;
                })).await;
            },
            "move" => {
                let nation = event.actor.expect(&format!("{} event doesn't have a nation", event.category));
                let region = event.destination.expect(&format!("{} event doesn't have a region", event.category));

                let channels = {
                    let queues = data.inner.queues.lock().await;

                    queues.values().flat_map(|queue| {
                        if region == queue.region {
                            Some(queue.channel)
                        } else { None }
                    }).collect::<Vec<_>>()
                };

                for queue in channels {
                    ReportEntry::mark_move(&data.inner.pool, queue, &nation, event.time).await;
                }
            }
            _ => ()
        }
    }
}
