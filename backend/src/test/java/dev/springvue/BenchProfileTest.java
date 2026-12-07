package dev.springvue;

import com.zaxxer.hikari.HikariDataSource;
import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.context.annotation.Import;
import org.springframework.core.env.Environment;
import org.springframework.test.context.ActiveProfiles;

import javax.sql.DataSource;

import static org.assertj.core.api.Assertions.assertThat;

/** The bench profile's pool settings reach Hikari; a misspelled key would silently fall back to defaults. */
@SpringBootTest
@ActiveProfiles({"test", "bench"})
@Import(TestcontainersConfiguration.class)
class BenchProfileTest {

    @Autowired
    private DataSource dataSource;

    @Autowired
    private Environment environment;

    @Test
    void poolIsFixedAtTenWithAFiveSecondWait() {
        HikariDataSource hikari = (HikariDataSource) dataSource;
        assertThat(hikari.getMaximumPoolSize()).isEqualTo(10);
        assertThat(hikari.getMinimumIdle()).isEqualTo(10);
        assertThat(hikari.getConnectionTimeout()).isEqualTo(5000);
    }

    @Test
    void threadSettingsAreExplicit() {
        assertThat(environment.getProperty("server.tomcat.threads.max", Integer.class)).isEqualTo(200);
        assertThat(environment.getProperty("spring.threads.virtual.enabled", Boolean.class)).isFalse();
    }
}
