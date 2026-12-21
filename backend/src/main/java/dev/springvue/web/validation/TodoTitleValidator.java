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
        // Postgres text can't store NUL, so saving it would fail with a 500.
        if (UnicodeText.containsNul(title)) {
            return false;
        }
        int length = UnicodeText.codePoints(UnicodeText.trim(title));
        return length >= 1 && length <= TodoTitle.MAX_CODE_POINTS;
    }
}
