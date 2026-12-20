package dev.springvue.config;

import jakarta.validation.constraints.AssertTrue;
import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.Positive;
import org.springframework.boot.context.properties.ConfigurationProperties;
import org.springframework.boot.context.properties.bind.DefaultValue;
import org.springframework.validation.annotation.Validated;

import java.nio.charset.StandardCharsets;

@Validated
@ConfigurationProperties(prefix = "app.jwt")
public record JwtProperties(
        @NotBlank(message = "is missing: set APP_JWT_SECRET, or run with the dev profile")
        String secret,
        // 0 or less would issue tokens that are already expired. Rust refuses the same values.
        @Positive(message = "must be a whole number of milliseconds above 0 (APP_JWT_EXPIRATION_MS)")
        @DefaultValue("1800000") long expirationMs) {

    public static final int MIN_SECRET_BYTES = 64;

    // HS512 needs a 64-byte key. Counted in UTF-8 bytes, not characters: the key is the secret's bytes.
    @AssertTrue(message = "app.jwt.secret must be at least " + MIN_SECRET_BYTES + " bytes")
    public boolean isSecretLongEnough() {
        return secret == null || secret.getBytes(StandardCharsets.UTF_8).length >= MIN_SECRET_BYTES;
    }
}
