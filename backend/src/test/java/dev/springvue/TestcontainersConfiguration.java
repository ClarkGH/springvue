package dev.springvue;

import org.springframework.boot.test.context.TestConfiguration;
import org.springframework.context.annotation.Bean;
import org.springframework.test.context.DynamicPropertyRegistrar;
import org.testcontainers.postgresql.PostgreSQLContainer;
import org.testcontainers.utility.MountableFile;

// Same major version as the local dev database. Runs the real roles script, then connects as the two roles
// the way the app does. Not @ServiceConnection: that would hand the container's superuser to both.
@TestConfiguration(proxyBeanMethods = false)
public class TestcontainersConfiguration {

    @Bean
    PostgreSQLContainer postgres() {
        return new PostgreSQLContainer("postgres:16-alpine")
                .withDatabaseName("springvue")
                .withCopyFileToContainer(MountableFile.forHostPath("db/roles.sql"),
                        "/docker-entrypoint-initdb.d/roles.sql");
    }

    @Bean
    DynamicPropertyRegistrar databaseProperties(PostgreSQLContainer postgres) {
        return registry -> {
            registry.add("spring.datasource.url", postgres::getJdbcUrl);
            registry.add("spring.datasource.password", () -> "springvue_app");
            registry.add("spring.flyway.password", () -> "springvue_owner");
        };
    }
}
