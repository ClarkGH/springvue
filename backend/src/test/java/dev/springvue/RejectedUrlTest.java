package dev.springvue;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.test.web.server.LocalServerPort;
import org.springframework.context.annotation.Import;
import org.springframework.test.context.ActiveProfiles;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.Socket;
import java.nio.charset.StandardCharsets;

import static org.assertj.core.api.Assertions.assertThat;

/**
 * R4: URLs the firewall or Tomcat refuse get the same ProblemDetail as every other error, without the path.
 * Raw sockets, because MockMvc skips Tomcat and HTTP clients normalize these paths before sending.
 */
@SpringBootTest(webEnvironment = SpringBootTest.WebEnvironment.RANDOM_PORT)
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class RejectedUrlTest {

    @LocalServerPort
    private int port;

    @ParameterizedTest
    @ValueSource(strings = {
            "/api/todos/%2e%2e/secret",
            "/api/todos;jsessionid=x",
            "/api//todos",
            "/api/todos%2F1",
            "/api/todos%5C1",
    })
    void rejectedUrlsGetAProblemDetailWithoutThePath(String path) throws IOException {
        String response = rawGet(path);

        assertThat(response).startsWith("HTTP/1.1 400");
        assertThat(response).containsIgnoringCase("Content-Type: application/problem+json");
        assertThat(body(response)).isEqualTo("{\"status\":400,\"title\":\"Bad Request\"}");
    }

    // Accepted gap: Tomcat refuses these while normalizing, before any app code, so the body is its HTML page.
    @Test
    void pathsAboveTheRootAre400WithoutEchoingThePath() throws IOException {
        String response = rawGet("/%2e%2e/etc/passwd");

        assertThat(response).startsWith("HTTP/1.1 400");
        assertThat(body(response)).doesNotContain("passwd").doesNotContainIgnoringCase("tomcat");
    }

    private String rawGet(String path) throws IOException {
        try (Socket socket = new Socket("127.0.0.1", port)) {
            socket.setSoTimeout(5000);
            OutputStream out = socket.getOutputStream();
            out.write(("GET " + path + " HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                    .getBytes(StandardCharsets.US_ASCII));
            out.flush();
            try (InputStream in = socket.getInputStream()) {
                return new String(in.readAllBytes(), StandardCharsets.UTF_8);
            }
        }
    }

    private static String body(String response) {
        String body = response.substring(response.indexOf("\r\n\r\n") + 4);
        // Tomcat may send the body chunked: "<hex size>\r\n<body>\r\n0\r\n\r\n".
        if (response.toLowerCase().contains("transfer-encoding: chunked")) {
            body = body.substring(body.indexOf("\r\n") + 2, body.lastIndexOf("\r\n0\r\n"));
        }
        return body;
    }
}
