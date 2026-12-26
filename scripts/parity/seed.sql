-- Run by run.sh on a fresh database, so ids are fixed: alice's todos are 1-3, bob's is 4, capped's are 5-1004.
-- Every password is "bench-password" (the bench's cost-10 hash).
\set ON_ERROR_STOP on

INSERT INTO users (username, password_hash, created_at)
SELECT name, '$2a$10$6u2tcENulWaFnRSVbEj.3.MYXFE99ybElg5Vk1dCRKPTHAi0Gdk/q', TIMESTAMPTZ '2026-01-01 00:00:00Z'
FROM unnest(ARRAY['alice', 'bob', 'capped']) AS name;

-- Fixed times with 0, 2 and 6 fraction digits: each backend's own formatting shows in the response.
INSERT INTO todos (title, completed, created_at, user_id) VALUES
    ('whole second', false, TIMESTAMPTZ '2026-01-02 03:04:05Z', 1),
    ('two digits', true, TIMESTAMPTZ '2026-01-02 03:04:05.12Z', 1),
    ('six digits', false, TIMESTAMPTZ '2026-01-02 03:04:05.123456Z', 1),
    ('bob''s todo', false, TIMESTAMPTZ '2026-01-03 00:00:00Z', 2);

-- At the 1,000 cap, so the next create is a 409.
INSERT INTO todos (title, completed, created_at, user_id)
SELECT format('todo %s', n), false, TIMESTAMPTZ '2026-01-04 00:00:00Z' + n * INTERVAL '1 second', 3
FROM generate_series(1, 1000) AS n;
