package dev.springvue.web.validation;

import jakarta.validation.Constraint;
import jakarta.validation.Payload;

import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;

/**
 * 1 to {@link #MAX_CODE_POINTS} characters after Unicode trimming, counted in code points like
 * Postgres's VARCHAR(255), so 255 emoji fit.
 */
@Target({ElementType.FIELD, ElementType.PARAMETER, ElementType.RECORD_COMPONENT})
@Retention(RetentionPolicy.RUNTIME)
@Constraint(validatedBy = TodoTitleValidator.class)
public @interface TodoTitle {

    int MAX_CODE_POINTS = 255;

    /** False for PUT, where a missing title means "leave it as is". */
    boolean required() default true;

    String message() default "must be 1 to 255 characters, not counting leading or trailing spaces, with no NUL or broken characters";

    Class<?>[] groups() default {};

    Class<? extends Payload>[] payload() default {};
}
