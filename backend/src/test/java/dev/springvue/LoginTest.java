package dev.springvue;

import dev.springvue.entity.User;
import dev.springvue.repository.UserRepository;
import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.webmvc.test.autoconfigure.AutoConfigureMockMvc;
import org.springframework.context.annotation.Import;
import org.springframework.http.MediaType;
import org.springframework.security.crypto.password.PasswordEncoder;
import org.springframework.test.context.ActiveProfiles;
import org.springframework.test.web.servlet.MockMvc;

import java.util.Arrays;
import java.util.UUID;

import static org.assertj.core.api.Assertions.assertThat;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

/** S1 and S2: login timing and the 72-byte bcrypt limit. */
@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class LoginTest {

    @Autowired
    private MockMvc mvc;

    @Autowired
    private UserRepository users;

    @Autowired
    private PasswordEncoder encoder;

    @Test
    void passwordOver72BytesIs400() throws Exception {
        login("anyone", "a".repeat(73), 400);
        login("anyone", "é".repeat(37), 400);
    }

    @Test
    void nulInUsernameIs400() throws Exception {
        login("any\\u0000one", "x", 400);
        login("anyone\\u0000", "x", 400);
    }

    @Test
    void passwordOf72BytesReachesTheCheck() throws Exception {
        login("anyone", "a".repeat(72), 401);
    }

    @Test
    void longPasswordSharingTheFirst72BytesDoesNotLogIn() throws Exception {
        String stored = "a".repeat(72);
        String username = newUser(stored);

        login(username, stored, 200);
        login(username, stored + "b", 400);
    }

    @Test
    void unknownAndKnownUsersTakeAboutTheSameTime() throws Exception {
        String known = newUser("the-real-password");
        login("warm-up", "x", 401);
        login(known, "x", 401);

        long unknown = medianNanos("nobody-" + UUID.randomUUID());
        long wrongPassword = medianNanos(known);

        // Before the fix this ratio was about 15 (6 ms vs. 90 ms).
        double ratio = (double) wrongPassword / unknown;
        assertThat(ratio).isBetween(0.5, 2.0);
    }

    private long medianNanos(String username) throws Exception {
        long[] times = new long[7];
        for (int i = 0; i < times.length; i++) {
            long start = System.nanoTime();
            login(username, "wrong-password", 401);
            times[i] = System.nanoTime() - start;
        }
        Arrays.sort(times);
        return times[times.length / 2];
    }

    private String newUser(String password) {
        User user = new User();
        user.setUsername("login-" + UUID.randomUUID());
        user.setPasswordHash(encoder.encode(password));
        return users.save(user).getUsername();
    }

    private void login(String username, String password, int expected) throws Exception {
        mvc.perform(post("/api/auth/login")
                        .contentType(MediaType.APPLICATION_JSON)
                        .content("{\"username\":\"" + username + "\",\"password\":\"" + password + "\"}"))
                .andExpect(status().is(expected));
    }
}
