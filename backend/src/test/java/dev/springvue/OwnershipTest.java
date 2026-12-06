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
import org.springframework.test.web.servlet.request.MockHttpServletRequestBuilder;

import java.util.UUID;

import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.delete;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.put;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.jsonPath;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

/** One user can never read, change or delete another user's todo. */
@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class OwnershipTest {

    private static final String PASSWORD = "ownership-password";

    @Autowired
    private MockMvc mvc;

    @Autowired
    private UserRepository users;

    @Autowired
    private PasswordEncoder encoder;

    private String alice;
    private String bob;
    private long aliceTodo;

    @BeforeEach
    void setUp() throws Exception {
        alice = tokenFor(newUser());
        bob = tokenFor(newUser());
        String body = mvc.perform(as(alice, post("/api/todos")).contentType(MediaType.APPLICATION_JSON)
                        .content("{\"title\":\"alice's\"}"))
                .andExpect(status().isCreated())
                .andReturn().getResponse().getContentAsString();
        aliceTodo = JsonPath.<Number>read(body, "$.id").longValue();
    }

    @Test
    void anotherUserGets404OnEveryEndpoint() throws Exception {
        mvc.perform(as(bob, get("/api/todos/" + aliceTodo))).andExpect(status().isNotFound());
        mvc.perform(as(bob, put("/api/todos/" + aliceTodo)).contentType(MediaType.APPLICATION_JSON)
                .content("{\"title\":\"bob was here\",\"completed\":true}")).andExpect(status().isNotFound());
        mvc.perform(as(bob, delete("/api/todos/" + aliceTodo))).andExpect(status().isNotFound());

        mvc.perform(as(alice, get("/api/todos/" + aliceTodo)))
                .andExpect(status().isOk())
                .andExpect(jsonPath("$.title").value("alice's"))
                .andExpect(jsonPath("$.completed").value(false));
    }

    @Test
    void listsOnlyShowYourOwnTodos() throws Exception {
        mvc.perform(as(bob, get("/api/todos"))).andExpect(status().isOk()).andExpect(jsonPath("$.length()").value(0));
        mvc.perform(as(alice, get("/api/todos"))).andExpect(jsonPath("$.length()").value(1));
    }

    @Test
    void deletingTwiceIs404TheSecondTime() throws Exception {
        mvc.perform(as(alice, delete("/api/todos/" + aliceTodo))).andExpect(status().isNoContent());
        mvc.perform(as(alice, delete("/api/todos/" + aliceTodo))).andExpect(status().isNotFound());
        mvc.perform(as(alice, get("/api/todos/" + aliceTodo))).andExpect(status().isNotFound());
    }

    private MockHttpServletRequestBuilder as(String token, MockHttpServletRequestBuilder request) {
        return request.header("Authorization", "Bearer " + token);
    }

    private String newUser() {
        User user = new User();
        user.setUsername("owner-" + UUID.randomUUID());
        user.setPasswordHash(encoder.encode(PASSWORD));
        return users.save(user).getUsername();
    }

    private String tokenFor(String username) throws Exception {
        String body = mvc.perform(post("/api/auth/login").contentType(MediaType.APPLICATION_JSON)
                        .content("{\"username\":\"" + username + "\",\"password\":\"" + PASSWORD + "\"}"))
                .andExpect(status().isOk())
                .andReturn().getResponse().getContentAsString();
        return JsonPath.read(body, "$.token");
    }
}
