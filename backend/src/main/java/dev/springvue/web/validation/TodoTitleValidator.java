package dev.springvue.web.validation;

import jakarta.validation.ConstraintValidator;
import jakarta.validation.ConstraintValidatorContext;

public class TodoTitleValidator implements ConstraintValidator<TodoTitle, String> {

    private boolean required;

    @Override
    public void initialize(TodoTitle annotation) {
        required = annotation.required();
    }

    @Override
    public boolean isValid(String title, ConstraintValidatorContext context) {
        if (title == null) {
            return !required;
        }
        // Postgres can't store either: a NUL fails with a 500, half a surrogate pair silently becomes "?".
        if (UnicodeText.containsNul(title) || UnicodeText.containsUnpairedSurrogate(title)) {
            return false;
        }
        int length = UnicodeText.codePoints(UnicodeText.trim(title));
        return length >= 1 && length <= TodoTitle.MAX_CODE_POINTS;
    }
}
