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
import org.springframework.test.web.servlet.ResultActions;
import org.springframework.test.web.servlet.request.MockHttpServletRequestBuilder;

import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.UUID;

import static org.assertj.core.api.Assertions.assertThat;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.put;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.content;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.jsonPath;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

/** S5: input bounds, and one ProblemDetail error shape everywhere. */
@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class ValidationTest {

    private static final String PASSWORD = "validation-password";

    @Autowired
    private MockMvc mvc;

    @Autowired
    private UserRepository users;

    @Autowired
    private PasswordEncoder encoder;

    private String token;

    @BeforeEach
    void logIn() throws Exception {
        token = tokenFor(newUser());
    }

    @Test
    void titleOf256CharactersIs400() throws Exception {
        expectProblem(createTodo("a".repeat(256)), 400);
    }

    @Test
    void titleLengthIsCountedInCodePoints() throws Exception {
        String emoji = "😀".repeat(255); // 255 code points, 510 UTF-16 units
        createTodo(emoji).andExpect(status().isCreated()).andExpect(jsonPath("$.title").value(emoji));
    }

    @Test
    void titleIsTrimmedOfUnicodeWhitespace() throws Exception {
        createTodo("\u00A0 milk \u2003").andExpect(status().isCreated()).andExpect(jsonPath("$.title").value("milk"));
    }

    @Test
    void blankTitlesAre400() throws Exception {
        expectProblem(createTodo("   "), 400);
        expectProblem(createTodo("\u00A0\u00A0"), 400);
        expectProblem(send(post("/api/todos"), "{}"), 400);
    }

    @Test
    void nulInTitleIs400OnPostAndPut() throws Exception {
        String title = "{\"title\":\"a\\u0000b\"}";
        expectProblem(send(post("/api/todos"), title), 400);
        expectProblem(send(put("/api/todos/" + createdId("milk")), title), 400);
    }

    @Test
    void halfASurrogatePairInTitleIs400() throws Exception {
        expectProblem(createTodo("a\\ud800b"), 400);
        expectProblem(createTodo("\\ude00\\ud83d"), 400);
        createTodo("\\ud83d\\ude00").andExpect(status().isCreated()).andExpect(jsonPath("$.title").value("😀"));
    }

    @Test
    void createdAtIsTheSameWhenReadBack() throws Exception {
        String created = createTodo("milk").andExpect(status().isCreated()).andReturn().getResponse().getContentAsString();

        mvc.perform(auth(get("/api/todos/" + JsonPath.<Number>read(created, "$.id"))))
                .andExpect(jsonPath("$.createdAt").value(JsonPath.<String>read(created, "$.createdAt")));
    }

    // Rust copies these texts, so a Spring upgrade that changes one has to fail here.
    @Test
    void errorDetailsKeepTheTextRustCopies() throws Exception {
        expectProblem(createTodo(" "), 400).andExpect(jsonPath("$.detail").value("Invalid request content."));
        expectProblem(send(post("/api/todos"), "{"), 400).andExpect(jsonPath("$.detail").value("Failed to read request"));
        expectProblem(mvc.perform(auth(get("/api/todos/abc"))), 400)
                .andExpect(jsonPath("$.detail").value("Failed to convert 'id' with value: 'abc'"));
    }

    @Test
    void blankPutTitleIs400NotIgnored() throws Exception {
        long id = createdId("keep me");
        expectProblem(send(put("/api/todos/" + id), "{\"title\":\" \"}"), 400);
        expectProblem(send(put("/api/todos/" + id), "{\"title\":\"" + "a".repeat(256) + "\"}"), 400);
    }

    @Test
    void putWithoutTitleKeepsIt() throws Exception {
        long id = createdId("keep me");
        send(put("/api/todos/" + id), "{\"completed\":true}")
                .andExpect(status().isOk())
                .andExpect(jsonPath("$.title").value("keep me"))
                .andExpect(jsonPath("$.completed").value(true));
    }

    @Test
    void bodyOver16KbIs413() throws Exception {
        String big = "{\"title\":\"x\",\"pad\":\"" + "a".repeat(16 * 1024) + "\"}";
        expectProblem(send(post("/api/todos"), big), 413);
    }

    @Test
    void malformedJsonIs400() throws Exception {
        expectProblem(send(post("/api/todos"), "{\"title\":"), 400);
    }

    @Test
    void wrongJsonTypesAre400NotCoerced() throws Exception {
        long id = createdId("typed");
        expectProblem(send(post("/api/todos"), "{\"title\":5}"), 400);
        expectProblem(send(post("/api/todos"), "{\"title\":1.5}"), 400);
        expectProblem(send(post("/api/todos"), "{\"title\":true}"), 400);
        expectProblem(send(put("/api/todos/" + id), "{\"completed\":\"true\"}"), 400);
        expectProblem(send(put("/api/todos/" + id), "{\"completed\":\"\"}"), 400);
        expectProblem(send(put("/api/todos/" + id), "{\"completed\":1}"), 400);
        expectProblem(mvc.perform(post("/api/auth/login").contentType(MediaType.APPLICATION_JSON)
                .content("{\"username\":123,\"password\":\"x\"}")), 400);
    }

    @Test
    void nullCompletedStillMeansLeaveItAsIs() throws Exception {
        long id = createdId("untouched");
        send(put("/api/todos/" + id), "{\"completed\":null}")
                .andExpect(status().isOk())
                .andExpect(jsonPath("$.completed").value(false));
    }

    @Test
    void badIdsAre400() throws Exception {
        expectProblem(mvc.perform(auth(get("/api/todos/abc"))), 400);
        expectProblem(mvc.perform(auth(get("/api/todos/99999999999999999999"))), 400);
    }

    @Test
    void anotherUsersTodoLooksMissing() throws Exception {
        long id = createdId("mine");
        token = tokenFor(newUser());
        expectProblem(mvc.perform(auth(get("/api/todos/" + id))), 404);
        expectProblem(mvc.perform(auth(get("/api/todos/" + Long.MAX_VALUE))), 404);
    }

    @Test
    void errorsFromSecurityAndFromControllersLookTheSame() throws Exception {
        String fromSecurity = expectProblem(mvc.perform(get("/api/todos")), 401)
                .andReturn().getResponse().getContentAsString();
        String fromMvc = expectProblem(mvc.perform(auth(get("/api/todos/" + Long.MAX_VALUE))), 404)
                .andReturn().getResponse().getContentAsString();

        assertThat(JsonPath.<Map<String, Object>>read(fromSecurity, "$").keySet())
                .isEqualTo(JsonPath.<Map<String, Object>>read(fromMvc, "$").keySet());
    }

    @Test
    void loginInputIsBounded() throws Exception {
        expectProblem(login("a".repeat(256), "x"), 400);
        expectProblem(login("someone", "a".repeat(73)), 400);
        expectProblem(login("nobody", "wrong"), 401);
    }

    private ResultActions expectProblem(ResultActions result, int status) throws Exception {
        return result.andExpect(status().is(status))
                .andExpect(content().contentTypeCompatibleWith(MediaType.APPLICATION_PROBLEM_JSON))
                .andExpect(jsonPath("$.status").value(status))
                .andExpect(jsonPath("$.title").isString());
    }

    private ResultActions createTodo(String title) throws Exception {
        return send(post("/api/todos"), "{\"title\":\"" + title + "\"}");
    }

    private long createdId(String title) throws Exception {
        String body = createTodo(title).andExpect(status().isCreated()).andReturn().getResponse().getContentAsString();
        return JsonPath.<Number>read(body, "$.id").longValue();
    }

    private ResultActions send(MockHttpServletRequestBuilder request, String json) throws Exception {
        return mvc.perform(auth(request)
                .contentType(MediaType.APPLICATION_JSON)
                .content(json.getBytes(StandardCharsets.UTF_8)));
    }

    private MockHttpServletRequestBuilder auth(MockHttpServletRequestBuilder request) {
        return request.header("Authorization", "Bearer " + token);
    }

    private ResultActions login(String username, String password) throws Exception {
        return mvc.perform(post("/api/auth/login")
                .contentType(MediaType.APPLICATION_JSON)
                .content("{\"username\":\"" + username + "\",\"password\":\"" + password + "\"}"));
    }

    private String newUser() {
        User user = new User();
        user.setUsername("validation-" + UUID.randomUUID());
        user.setPasswordHash(encoder.encode(PASSWORD));
        return users.save(user).getUsername();
    }

    private String tokenFor(String username) throws Exception {
        String body = login(username, PASSWORD).andExpect(status().isOk()).andReturn().getResponse().getContentAsString();
        return JsonPath.read(body, "$.token");
    }
}
