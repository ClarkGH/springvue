package dev.springvue;

import com.jayway.jsonpath.JsonPath;
import dev.springvue.entity.User;
import dev.springvue.repository.UserRepository;
import dev.springvue.service.TodoService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.webmvc.test.autoconfigure.AutoConfigureMockMvc;
import org.springframework.context.annotation.Import;
import org.springframework.http.MediaType;
import org.springframework.jdbc.core.JdbcTemplate;
import org.springframework.security.crypto.password.PasswordEncoder;
import org.springframework.test.context.ActiveProfiles;
import org.springframework.test.web.servlet.MockMvc;
import org.springframework.test.web.servlet.ResultActions;

import java.util.UUID;

import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.delete;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.content;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.jsonPath;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

/** S6: at most 1,000 todos per user. */
@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class TodoLimitTest {

    private static final String PASSWORD = "limit-password";

    @Autowired
    private MockMvc mvc;

    @Autowired
    private UserRepository users;

    @Autowired
    private PasswordEncoder encoder;

    @Autowired
    private JdbcTemplate jdbc;

    private User user;
    private String token;

    @BeforeEach
    void userWith999Todos() throws Exception {
        user = new User();
        user.setUsername("limit-" + UUID.randomUUID());
        user.setPasswordHash(encoder.encode(PASSWORD));
        user = users.save(user);
        jdbc.update("insert into todos (title, completed, created_at, user_id) "
                + "select 'seed ' || n, false, now(), ? from generate_series(1, ?) n",
                user.getId(), TodoService.MAX_TODOS_PER_USER - 1);
        token = tokenFor(user.getUsername());
    }

    @Test
    void the1000thIsAllowedAndThe1001stIs409() throws Exception {
        create().andExpect(status().isCreated());

        create().andExpect(status().isConflict())
                .andExpect(content().contentTypeCompatibleWith(MediaType.APPLICATION_PROBLEM_JSON))
                .andExpect(jsonPath("$.status").value(409))
                .andExpect(jsonPath("$.detail").value("You can have at most 1000 todos."));
    }

    @Test
    void deletingOneMakesRoomAgain() throws Exception {
        String body = create().andExpect(status().isCreated()).andReturn().getResponse().getContentAsString();
        long id = JsonPath.<Number>read(body, "$.id").longValue();
        create().andExpect(status().isConflict());

        mvc.perform(delete("/api/todos/" + id).header("Authorization", "Bearer " + token))
                .andExpect(status().isNoContent());

        create().andExpect(status().isCreated());
    }

    @Test
    void otherUsersAreNotAffected() throws Exception {
        create().andExpect(status().isCreated());
        create().andExpect(status().isConflict());

        User other = new User();
        other.setUsername("limit-other-" + UUID.randomUUID());
        other.setPasswordHash(encoder.encode(PASSWORD));
        token = tokenFor(users.save(other).getUsername());

        create().andExpect(status().isCreated());
    }

    private ResultActions create() throws Exception {
        return mvc.perform(post("/api/todos")
                .header("Authorization", "Bearer " + token)
                .contentType(MediaType.APPLICATION_JSON)
                .content("{\"title\":\"one more\"}"));
    }

    private String tokenFor(String username) throws Exception {
        String body = mvc.perform(post("/api/auth/login").contentType(MediaType.APPLICATION_JSON)
                        .content("{\"username\":\"" + username + "\",\"password\":\"" + PASSWORD + "\"}"))
                .andExpect(status().isOk())
                .andReturn().getResponse().getContentAsString();
        return JsonPath.read(body, "$.token");
    }
}
