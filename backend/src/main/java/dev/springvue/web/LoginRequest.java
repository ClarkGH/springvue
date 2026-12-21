package dev.springvue.web;

import dev.springvue.security.LoginService;
import dev.springvue.web.validation.UnicodeText;
import jakarta.validation.constraints.AssertTrue;
import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.Size;

public record LoginRequest(
        @NotBlank @Size(max = 255) String username,
        @NotBlank String password) {

    // Postgres text can't store NUL, so the user lookup would fail with a 500.
    @AssertTrue(message = "username must not contain a NUL character")
    public boolean isUsernameStorable() {
        return username == null || !UnicodeText.containsNul(username);
    }

    @AssertTrue(message = "password must be at most " + LoginService.MAX_PASSWORD_BYTES + " bytes")
    public boolean isPasswordWithinBcryptLimit() {
        return password == null || !LoginService.passwordTooLong(password);
    }
}
