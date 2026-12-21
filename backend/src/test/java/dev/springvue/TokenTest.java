package dev.springvue;

import com.jayway.jsonpath.JsonPath;
import dev.springvue.config.JwtProperties;
import dev.springvue.entity.User;
import dev.springvue.repository.UserRepository;
import dev.springvue.security.JwtService;
import io.jsonwebtoken.JwtBuilder;
import io.jsonwebtoken.Jwts;
import io.jsonwebtoken.security.Keys;
import io.jsonwebtoken.security.MacAlgorithm;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.extension.ExtendWith;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.test.system.CapturedOutput;
import org.springframework.boot.test.system.OutputCaptureExtension;
import org.springframework.boot.webmvc.test.autoconfigure.AutoConfigureMockMvc;
import org.springframework.context.annotation.Import;
import org.springframework.http.MediaType;
import org.springframework.security.crypto.password.PasswordEncoder;
import org.springframework.test.context.ActiveProfiles;
import org.springframework.test.web.servlet.MockMvc;

import javax.crypto.SecretKey;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.Date;
import java.util.UUID;

import static org.assertj.core.api.Assertions.assertThat;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

/** S7: token contents, and the checks the auth filter makes on every request. */
@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
@ExtendWith(OutputCaptureExtension.class)
class TokenTest {

    private static final String PASSWORD = "token-test-password";

    @Autowired
    private MockMvc mvc;

    @Autowired
    private UserRepository users;

    @Autowired
    private PasswordEncoder encoder;

    @Autowired
    private JwtProperties jwt;

    @Test
    void issuedTokenIsHs512WithIssuerAudienceAndThirtyMinuteLifetime() throws Exception {
        String token = login(newUser().getUsername());
        String[] parts = token.split("\\.");
        String header = decode(parts[0]);
        String payload = decode(parts[1]);

        assertThat(JsonPath.<String>read(header, "$.alg")).isEqualTo("HS512");
        assertThat(JsonPath.<String>read(payload, "$.iss")).isEqualTo(JwtService.ISSUER);
        assertThat(JsonPath.<Object>read(payload, "$.aud").toString()).contains(JwtService.AUDIENCE);
        long lifetime = JsonPath.<Number>read(payload, "$.exp").longValue() - JsonPath.<Number>read(payload, "$.iat").longValue();
        assertThat(lifetime).isEqualTo(30 * 60);
    }

    @Test
    void tokenStopsWorkingWhenTheUserIsDeleted() throws Exception {
        User user = newUser();
        String token = login(user.getUsername());
        expectStatus(token, 200);

        users.delete(user);

        expectStatus(token, 401);
    }

    @Test
    void validTokenWithAnotherHmacAlgorithmIsRejected() throws Exception {
        String username = newUser().getUsername();
        expectStatus(token(username, Jwts.SIG.HS256).compact(), 401);
        expectStatus(token(username, Jwts.SIG.HS384).compact(), 401);
    }

    @Test
    void tokenWithoutExpirationIsRejected() throws Exception {
        String noExpiration = Jwts.builder()
                .issuer(JwtService.ISSUER)
                .audience().add(JwtService.AUDIENCE).and()
                .subject(newUser().getUsername())
                .signWith(key(), Jwts.SIG.HS512)
                .compact();
        expectStatus(noExpiration, 401);
    }

    @Test
    void tokenSignedWithAnotherSecretIsRejected() throws Exception {
        SecretKey otherKey = Keys.hmacShaKeyFor("x".repeat(JwtProperties.MIN_SECRET_BYTES).getBytes(StandardCharsets.UTF_8));
        String forged = token(newUser().getUsername(), Jwts.SIG.HS512).signWith(otherKey, Jwts.SIG.HS512).compact();
        expectStatus(forged, 401);
    }

    @Test
    void wrongIssuerIsRejected() throws Exception {
        expectStatus(token(newUser().getUsername(), Jwts.SIG.HS512).issuer("someone-else").compact(), 401);
    }

    @Test
    void missingAudienceIsRejected() throws Exception {
        String noAudience = Jwts.builder()
                .issuer(JwtService.ISSUER)
                .subject(newUser().getUsername())
                .expiration(new Date(System.currentTimeMillis() + 60_000))
                .signWith(key(), Jwts.SIG.HS512)
                .compact();
        expectStatus(noAudience, 401);
    }

    @Test
    void unsignedTokenIsRejected() throws Exception {
        String unsigned = Jwts.builder()
                .issuer(JwtService.ISSUER)
                .audience().add(JwtService.AUDIENCE).and()
                .subject(newUser().getUsername())
                .expiration(new Date(System.currentTimeMillis() + 60_000))
                .compact();
        assertThat(decode(unsigned.split("\\.")[0])).contains("\"none\"");
        expectStatus(unsigned, 401);
    }

    @Test
    void rejectedTokensAreLoggedWithoutTheToken(CapturedOutput output) throws Exception {
        String forged = token(newUser().getUsername(), Jwts.SIG.HS512).issuer("someone-else").compact();
        expectStatus(forged, 401);

        assertThat(output).contains("Rejected bearer token");
        assertThat(output).doesNotContain(forged);
        assertThat(output).doesNotContain(forged.split("\\.")[2]);
    }

    private User newUser() {
        User user = new User();
        user.setUsername("token-" + UUID.randomUUID());
        user.setPasswordHash(encoder.encode(PASSWORD));
        return users.save(user);
    }

    private String login(String username) throws Exception {
        String body = mvc.perform(post("/api/auth/login")
                        .contentType(MediaType.APPLICATION_JSON)
                        .content("{\"username\":\"" + username + "\",\"password\":\"" + PASSWORD + "\"}"))
                .andExpect(status().isOk())
                .andReturn().getResponse().getContentAsString();
        return JsonPath.read(body, "$.token");
    }

    /** A token that would pass every check if signed with HS512. */
    private JwtBuilder token(String username, MacAlgorithm algorithm) {
        return Jwts.builder()
                .issuer(JwtService.ISSUER)
                .audience().add(JwtService.AUDIENCE).and()
                .subject(username)
                .issuedAt(new Date())
                .expiration(new Date(System.currentTimeMillis() + 60_000))
                .signWith(key(), algorithm);
    }

    private SecretKey key() {
        return Keys.hmacShaKeyFor(jwt.secret().getBytes(StandardCharsets.UTF_8));
    }

    private void expectStatus(String token, int expected) throws Exception {
        mvc.perform(get("/api/todos").header("Authorization", "Bearer " + token))
                .andExpect(status().is(expected));
    }

    private static String decode(String base64Url) {
        return new String(Base64.getUrlDecoder().decode(base64Url), StandardCharsets.UTF_8);
    }
}
