package dev.springvue.web;

import dev.springvue.security.LoginService;
import jakarta.validation.constraints.AssertTrue;
import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.Size;

public record LoginRequest(
        @NotBlank @Size(max = 255) String username,
        @NotBlank String password) {

    @AssertTrue(message = "password must be at most " + LoginService.MAX_PASSWORD_BYTES + " bytes")
    public boolean isPasswordWithinBcryptLimit() {
        return password == null || !LoginService.passwordTooLong(password);
    }
}
