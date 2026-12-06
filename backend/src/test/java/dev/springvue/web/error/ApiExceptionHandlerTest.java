package dev.springvue.web.error;

import org.junit.jupiter.api.Test;
import org.springframework.http.ProblemDetail;
import org.springframework.mock.web.MockHttpServletRequest;

import static org.assertj.core.api.Assertions.assertThat;

class ApiExceptionHandlerTest {

    @Test
    void unexpectedErrorsGetAGeneric500() {
        ProblemDetail problem = new ApiExceptionHandler().unexpected(
                new IllegalStateException("password=hunter2 at db-01"), new MockHttpServletRequest("GET", "/api/todos"));

        assertThat(problem.getStatus()).isEqualTo(500);
        assertThat(problem.getDetail()).isNull();
        assertThat(String.valueOf(problem.getProperties())).doesNotContain("hunter2");
    }
}
