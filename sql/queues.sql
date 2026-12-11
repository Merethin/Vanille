CREATE TABLE queues (
    channel_id BIGINT PRIMARY KEY,
    message_id BIGINT NOT NULL,
    region TEXT NOT NULL,
    size BIGINT NOT NULL,
    excluded_regions TEXT[] NOT NULL DEFAULT '{}',
    regex_filters TEXT[] NOT NULL DEFAULT '{}'
    settings JSONB,
);
