package dev.springvue.config;

import org.junit.jupiter.api.Test;
import org.springframework.boot.context.properties.EnableConfigurationProperties;
import org.springframework.boot.test.context.runner.ApplicationContextRunner;
import org.springframework.context.annotation.Configuration;

import static org.assertj.core.api.Assertions.assertThat;

class JwtPropertiesTest {

    @Configuration(proxyBeanMethods = false)
    @EnableConfigurationProperties(JwtProperties.class)
    static class Config {
    }

    private final ApplicationContextRunner runner = new ApplicationContextRunner()
            .withUserConfiguration(Config.class);

    @Test
    void missingSecretStopsStartup() {
        runner.run(context -> assertThat(context)
                .hasFailed()
                .getFailure().rootCause().hasMessageContaining("APP_JWT_SECRET"));
    }

    @Test
    void blankSecretStopsStartup() {
        runner.withPropertyValues("app.jwt.secret=   ")
                .run(context -> assertThat(context).hasFailed());
    }

    @Test
    void secretShorterThan64BytesStopsStartup() {
        runner.withPropertyValues("app.jwt.secret=" + "a".repeat(63))
                .run(context -> assertThat(context)
                        .hasFailed()
                        .getFailure().rootCause().hasMessageContaining("at least 64 bytes"));
    }

    @Test
    void lengthIsCountedInBytesNotCharacters() {
        // 32 characters, 64 UTF-8 bytes.
        runner.withPropertyValues("app.jwt.secret=" + "é".repeat(32))
                .run(context -> assertThat(context).hasNotFailed());
    }

    @Test
    void zeroLifetimeStopsStartup() {
        runner.withPropertyValues("app.jwt.secret=" + "a".repeat(64), "app.jwt.expiration-ms=0")
                .run(context -> assertThat(context)
                        .hasFailed()
                        .getFailure().rootCause().hasMessageContaining("APP_JWT_EXPIRATION_MS"));
    }

    @Test
    void negativeLifetimeStopsStartup() {
        runner.withPropertyValues("app.jwt.secret=" + "a".repeat(64), "app.jwt.expiration-ms=-1")
                .run(context -> assertThat(context).hasFailed());
    }

    @Test
    void nonNumericLifetimeStopsStartup() {
        runner.withPropertyValues("app.jwt.secret=" + "a".repeat(64), "app.jwt.expiration-ms=30m")
                .run(context -> assertThat(context).hasFailed());
    }

    @Test
    void blankLifetimeStopsStartup() {
        runner.withPropertyValues("app.jwt.secret=" + "a".repeat(64), "app.jwt.expiration-ms=")
                .run(context -> assertThat(context).hasFailed());
    }

    @Test
    void validSecretBindsWithThirtyMinuteDefault() {
        runner.withPropertyValues("app.jwt.secret=" + "a".repeat(64))
                .run(context -> {
                    assertThat(context).hasNotFailed();
                    assertThat(context.getBean(JwtProperties.class).expirationMs()).isEqualTo(1_800_000L);
                });
    }
}
