-- Two database roles (S10): springvue_owner owns the schema and runs Flyway; springvue_app is what the
-- running app (Java and Rust) logs in as, and can only read and write rows.
-- Run as a superuser, connected to the springvue database:
--   sudo -u postgres psql -d springvue -f backend/db/roles.sql
-- Safe to rerun. The passwords are dev-only; set real ones with ALTER ROLE ... PASSWORD.

DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'springvue_owner') THEN
        CREATE ROLE springvue_owner LOGIN PASSWORD 'springvue_owner';
    END IF;
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'springvue_app') THEN
        CREATE ROLE springvue_app LOGIN PASSWORD 'springvue_app';
    END IF;
END
$$;

-- Before PostgreSQL 15, every role could create objects in public.
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
GRANT USAGE, CREATE ON SCHEMA public TO springvue_owner;
GRANT USAGE ON SCHEMA public TO springvue_app;

-- Tables Flyway creates later (as springvue_owner) get the runtime grants automatically.
ALTER DEFAULT PRIVILEGES FOR ROLE springvue_owner IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO springvue_app;
ALTER DEFAULT PRIVILEGES FOR ROLE springvue_owner IN SCHEMA public
    GRANT USAGE ON SEQUENCES TO springvue_app;

-- Tables that already exist.
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO springvue_app;
GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO springvue_app;
