-- Run by reseed.sh with -v users=N -v todos=M. Every user's password is "bench-password".
\set ON_ERROR_STOP on

TRUNCATE todos, users RESTART IDENTITY;

-- One cost-10 hash for everyone (Spring's BCryptPasswordEncoder), so seeding takes no bcrypt time.
INSERT INTO users (username, password_hash, created_at)
SELECT format('bench-%s', lpad(n::text, 4, '0')),
       '$2a$10$6u2tcENulWaFnRSVbEj.3.MYXFE99ybElg5Vk1dCRKPTHAi0Gdk/q',
       now()
FROM generate_series(1, :users) AS n;

-- Distinct times: the list is newest-first, and ties would come back in any order.
INSERT INTO todos (title, completed, created_at, user_id)
SELECT format('todo %s', t), t % 3 = 0, now() - t * interval '1 second', u.id
FROM users u CROSS JOIN generate_series(1, :todos) AS t;

VACUUM ANALYZE users, todos;
