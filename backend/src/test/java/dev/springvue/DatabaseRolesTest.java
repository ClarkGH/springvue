package dev.springvue;

import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.context.annotation.Import;
import org.springframework.dao.DataAccessException;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.test.context.ActiveProfiles;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

/** S10: the app runs as springvue_app, which can read and write rows but can't change the schema. */
@SpringBootTest
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class DatabaseRolesTest {

    @Autowired
    private JdbcTemplate jdbc;

    @Test
    void appConnectsAsTheRuntimeRole() {
        assertThat(jdbc.queryForObject("select current_user", String.class)).isEqualTo("springvue_app");
    }

    @Test
    void flywayRanAsTheSchemaOwner() {
        assertThat(jdbc.queryForObject("select tableowner from pg_tables where tablename = 'todos'", String.class))
                .isEqualTo("springvue_owner");
    }

    @Test
    void runtimeRoleCanReadAndWriteRows() {
        assertThat(jdbc.queryForObject(
                "select has_table_privilege('todos', 'select, insert, update, delete')", Boolean.class)).isTrue();
        assertThat(jdbc.queryForObject(
                "select has_sequence_privilege('todos_id_seq', 'usage')", Boolean.class)).isTrue();
    }

    @Test
    void runtimeRoleCannotChangeTheSchema() {
        assertThatThrownBy(() -> jdbc.execute("drop table todos")).isInstanceOf(DataAccessException.class);
        assertThatThrownBy(() -> jdbc.execute("alter table todos add column x int"))
                .isInstanceOf(DataAccessException.class);
        assertThatThrownBy(() -> jdbc.execute("create table sneaky (id int)")).isInstanceOf(DataAccessException.class);
        assertThatThrownBy(() -> jdbc.execute("truncate todos")).isInstanceOf(DataAccessException.class);
    }

    @Test
    void runtimeRoleCannotTouchMigrationHistory() {
        assertThat(jdbc.queryForObject(
                "select has_table_privilege('flyway_schema_history', 'select, insert, update, delete')",
                Boolean.class)).isFalse();
    }
}
