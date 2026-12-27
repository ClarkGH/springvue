use std::process::Command;

use sqlx::PgPool;
use testcontainers::{ContainerAsync, ImageExt, runners::AsyncRunner};
use testcontainers_modules::postgres::Postgres;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/..");

/// A throwaway Postgres set up like a real one: both roles from roles.sql, schema from Flyway.
/// The container is removed when this is dropped.
pub struct TestDb {
    _container: ContainerAsync<Postgres>,
    port: u16,
}

impl TestDb {
    pub async fn with_roles() -> TestDb {
        let container = Postgres::default()
            .with_db_name("springvue")
            .with_tag("16-alpine")
            .start()
            .await
            .expect("docker can start postgres:16-alpine");
        let port = container
            .get_host_port_ipv4(5432)
            .await
            .expect("postgres port is mapped");
        let db = TestDb {
            _container: container,
            port,
        };

        let roles = std::fs::read_to_string(format!("{ROOT}/backend/db/roles.sql"))
            .expect("roles.sql reads");
        let admin = PgPool::connect(&db.url("postgres", "postgres"))
            .await
            .expect("superuser connects");
        sqlx::raw_sql(&roles)
            .execute(&admin)
            .await
            .expect("roles.sql runs");
        admin.close().await;
        db
    }

    pub async fn migrated() -> TestDb {
        let db = TestDb::with_roles().await;
        db.migrate();
        db
    }

    pub fn migrate(&self) {
        let output = Command::new(format!("{ROOT}/backend/db/migrate.sh"))
            .arg(format!(
                "jdbc:postgresql://127.0.0.1:{}/springvue",
                self.port
            ))
            .output()
            .expect("migrate.sh starts");
        assert!(
            output.status.success(),
            "migrate.sh failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    pub fn url(&self, user: &str, password: &str) -> String {
        format!(
            "postgres://{user}:{password}@127.0.0.1:{}/springvue",
            self.port
        )
    }

    /// The runtime role, through the app's own pool settings.
    pub async fn app_pool(&self) -> PgPool {
        super::connect(&self.url("springvue_app", "springvue_app"))
            .await
            .expect("springvue_app connects")
    }
}
