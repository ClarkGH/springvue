-- roles.sql's default privileges give springvue_app every table the owner creates, this one included.
-- Editing it would break the next startup's Flyway validation (S10 review, 2026-12-22).
REVOKE ALL ON public.flyway_schema_history FROM springvue_app;
