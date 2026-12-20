package dev.springvue;

import dev.springvue.config.JwtProperties;
import io.jsonwebtoken.Jwts;
import io.jsonwebtoken.security.Keys;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.webmvc.test.autoconfigure.AutoConfigureMockMvc;
import org.springframework.context.annotation.Import;
import org.springframework.http.MediaType;
import org.springframework.test.context.ActiveProfiles;
import org.springframework.test.web.servlet.MockMvc;
import org.springframework.test.web.servlet.RequestBuilder;

import java.nio.charset.StandardCharsets;
import java.util.Date;

import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.delete;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.patch;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.put;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

/** S8: anything without a valid token gets 401, so the frontend can tell "log in again" from "not allowed". */
@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class UnauthenticatedApiTest {

    @Autowired
    private MockMvc mvc;

    @Autowired
    private JwtProperties jwt;

    @Test
    void everyTodoEndpointNeedsAToken() throws Exception {
        RequestBuilder[] requests = {
                get("/api/todos"),
                post("/api/todos").contentType(MediaType.APPLICATION_JSON).content("{\"title\":\"x\"}"),
                get("/api/todos/1"),
                put("/api/todos/1").contentType(MediaType.APPLICATION_JSON).content("{\"completed\":true}"),
                delete("/api/todos/1"),
        };
        for (RequestBuilder request : requests) {
            mvc.perform(request).andExpect(status().isUnauthorized());
        }
    }

    // Auth runs before routing, so these never reach 404, 405 or 415. Rust's auth middleware relies on that order.
    @Test
    void routingErrorsWithoutATokenGet401() throws Exception {
        RequestBuilder[] requests = {
                get("/api/nope"),
                patch("/api/todos/1").contentType(MediaType.APPLICATION_JSON).content("{}"),
                post("/api/todos").contentType(MediaType.TEXT_PLAIN).content("x"),
        };
        for (RequestBuilder request : requests) {
            mvc.perform(request).andExpect(status().isUnauthorized());
        }
    }

    @ParameterizedTest
    @ValueSource(strings = {"Bearer not-a-jwt", "Bearer ", "Basic dXNlcjpwYXNzd29yZA==", "bearer abc"})
    void badAuthorizationHeadersGet401(String header) throws Exception {
        mvc.perform(get("/api/todos").header("Authorization", header))
                .andExpect(status().isUnauthorized());
    }

    @Test
    void tokenSignedWithAnotherSecretGets401() throws Exception {
        String forged = Jwts.builder()
                .subject("smoke")
                .expiration(new Date(System.currentTimeMillis() + 60_000))
                .signWith(Keys.hmacShaKeyFor("some-other-secret-that-is-32-bytes-or-more".getBytes(StandardCharsets.UTF_8)))
                .compact();

        mvc.perform(get("/api/todos").header("Authorization", "Bearer " + forged))
                .andExpect(status().isUnauthorized());
    }

    @Test
    void expiredTokenGets401() throws Exception {
        long anHourAgo = System.currentTimeMillis() - 3_600_000;
        String expired = Jwts.builder()
                .subject("smoke")
                .issuedAt(new Date(anHourAgo - 60_000))
                .expiration(new Date(anHourAgo))
                .signWith(Keys.hmacShaKeyFor(jwt.secret().getBytes(StandardCharsets.UTF_8)))
                .compact();

        mvc.perform(get("/api/todos").header("Authorization", "Bearer " + expired))
                .andExpect(status().isUnauthorized());
    }

    @Test
    void loginStaysOpenWithoutAToken() throws Exception {
        mvc.perform(post("/api/auth/login").contentType(MediaType.APPLICATION_JSON).content("{}"))
                .andExpect(status().isBadRequest());
    }
}
