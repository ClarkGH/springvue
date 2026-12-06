package dev.springvue;

import com.jayway.jsonpath.JsonPath;
import dev.springvue.entity.User;
import dev.springvue.repository.UserRepository;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.webmvc.test.autoconfigure.AutoConfigureMockMvc;
import org.springframework.context.annotation.Import;
import org.springframework.http.MediaType;
import org.springframework.security.crypto.password.PasswordEncoder;
import org.springframework.test.context.ActiveProfiles;
import org.springframework.test.web.servlet.MockMvc;

import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.jsonPath;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

/** Checks the API still works end to end after the Spring Boot 4 upgrade. */
@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class ApiSmokeTest {

    private static final String USERNAME = "smoke";
    private static final String PASSWORD = "smoke-password";

    @Autowired
    private MockMvc mvc;

    @Autowired
    private UserRepository users;

    @Autowired
    private PasswordEncoder encoder;

    @BeforeEach
    void seedUser() {
        if (users.findByUsername(USERNAME).isEmpty()) {
            User user = new User();
            user.setUsername(USERNAME);
            user.setPasswordHash(encoder.encode(PASSWORD));
            users.save(user);
        }
    }

    @Test
    void loginReturnsTokenThatOpensTheTodoList() throws Exception {
        String token = login(PASSWORD);

        mvc.perform(get("/api/todos").header("Authorization", "Bearer " + token))
                .andExpect(status().isOk());
    }

    @Test
    void wrongPasswordIsRejected() throws Exception {
        mvc.perform(post("/api/auth/login")
                        .contentType(MediaType.APPLICATION_JSON)
                        .content(credentials("not-the-password")))
                .andExpect(status().isUnauthorized());
    }

    @Test
    void createdTodoShowsUpInTheList() throws Exception {
        String token = login(PASSWORD);

        mvc.perform(post("/api/todos")
                        .header("Authorization", "Bearer " + token)
                        .contentType(MediaType.APPLICATION_JSON)
                        .content("{\"title\":\"buy milk\"}"))
                .andExpect(status().isCreated())
                .andExpect(jsonPath("$.title").value("buy milk"))
                .andExpect(jsonPath("$.completed").value(false));

        mvc.perform(get("/api/todos").header("Authorization", "Bearer " + token))
                .andExpect(status().isOk())
                .andExpect(jsonPath("$[?(@.title == 'buy milk')]").exists());
    }

    private String login(String password) throws Exception {
        String body = mvc.perform(post("/api/auth/login")
                        .contentType(MediaType.APPLICATION_JSON)
                        .content(credentials(password)))
                .andExpect(status().isOk())
                .andReturn().getResponse().getContentAsString();
        return JsonPath.read(body, "$.token");
    }

    private static String credentials(String password) {
        return "{\"username\":\"" + USERNAME + "\",\"password\":\"" + password + "\"}";
    }
}
