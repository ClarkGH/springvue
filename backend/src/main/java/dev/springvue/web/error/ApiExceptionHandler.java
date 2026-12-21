package dev.springvue.web.error;

import dev.springvue.service.TodoLimitException;
import dev.springvue.service.TodoNotFoundException;
import jakarta.servlet.http.HttpServletRequest;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import org.springframework.http.HttpStatus;
import org.springframework.http.ProblemDetail;
import org.springframework.orm.ObjectOptimisticLockingFailureException;
import org.springframework.web.bind.annotation.ExceptionHandler;
import org.springframework.web.bind.annotation.RestControllerAdvice;
import org.springframework.web.servlet.mvc.method.annotation.ResponseEntityExceptionHandler;

/**
 * Every error from a controller becomes a ProblemDetail. The base class covers validation, bad JSON,
 * bad path variables and ResponseStatusException; this adds a generic 500 for anything else.
 */
@RestControllerAdvice
public class ApiExceptionHandler extends ResponseEntityExceptionHandler {

    private static final Logger log = LoggerFactory.getLogger(ApiExceptionHandler.class);

    @ExceptionHandler({TodoNotFoundException.class, ObjectOptimisticLockingFailureException.class})
    public ProblemDetail todoNotFound() {
        return ProblemDetail.forStatus(HttpStatus.NOT_FOUND);
    }

    @ExceptionHandler(TodoLimitException.class)
    public ProblemDetail todoLimit(TodoLimitException e) {
        return ProblemDetail.forStatusAndDetail(HttpStatus.CONFLICT, e.getMessage());
    }

    @ExceptionHandler(Exception.class)
    public ProblemDetail unexpected(Exception e, HttpServletRequest request) {
        // Details go to the log only; the body never echoes exception text.
        log.error("Unhandled error on {} {}", request.getMethod(), request.getRequestURI(), e);
        return ProblemDetail.forStatus(HttpStatus.INTERNAL_SERVER_ERROR);
    }
}
