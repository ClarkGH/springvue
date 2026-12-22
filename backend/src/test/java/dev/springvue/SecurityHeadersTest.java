package dev.springvue;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.webmvc.test.autoconfigure.AutoConfigureMockMvc;
import org.springframework.context.annotation.Import;
import org.springframework.test.context.ActiveProfiles;
import dev.springvue.web.error.ProblemWriter;
import org.springframework.http.MediaType;
import org.springframework.mock.web.MockHttpServletResponse;
import org.springframework.test.web.servlet.MockMvc;

import java.util.List;

import static org.assertj.core.api.Assertions.assertThat;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.post;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.header;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

/** S9: pages carry CSP, Referrer-Policy and Permissions-Policy; API responses don't, but every one gets Spring Security's defaults, to match Rust. */
@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class SecurityHeadersTest {

    @Autowired
    private MockMvc mvc;

    @ParameterizedTest
    @ValueSource(strings = {"/", "/login", "/some/client/route", "/favicon.ico"})
    void pagesGetSecurityHeaders(String path) throws Exception {
        mvc.perform(get(path))
                .andExpect(header().string("Content-Security-Policy",
                        "default-src 'self'; frame-src https://www.youtube-nocookie.com; "
                                + "object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"))
                .andExpect(header().string("Referrer-Policy", "strict-origin-when-cross-origin"))
                .andExpect(header().string("Permissions-Policy",
                        "camera=(), microphone=(), geolocation=(), payment=(), usb=()"));
    }

    @Test
    void apiResponsesDontGetPageHeaders() throws Exception {
        mvc.perform(get("/api/todos"))
                .andExpect(header().doesNotExist("Content-Security-Policy"))
                .andExpect(header().doesNotExist("Permissions-Policy"))
                .andExpect(header().doesNotExist("Referrer-Policy"));
    }

    @Test
    void everyApiResponseGetsSecurityDefaultsOnce() throws Exception {
        String big = "{\"title\":\"" + "a".repeat(16 * 1024) + "\"}";
        List<MockHttpServletResponse> responses = List.of(
                mvc.perform(get("/api/todos")).andExpect(status().isUnauthorized()).andReturn().getResponse(),
                mvc.perform(post("/api/auth/login").contentType(MediaType.APPLICATION_JSON).content("{"))
                        .andExpect(status().isBadRequest()).andReturn().getResponse(),
                mvc.perform(post("/api/auth/login").contentType(MediaType.APPLICATION_JSON).content(big))
                        .andExpect(status().isPayloadTooLarge()).andReturn().getResponse(),
                mvc.perform(get("/api/todos;x")).andExpect(status().isBadRequest()).andReturn().getResponse());
        for (MockHttpServletResponse response : responses) {
            ProblemWriter.SECURITY_HEADERS.forEach((name, value) ->
                    assertThat(response.getHeaders(name)).as(name).containsExactly(value));
        }
    }
}
