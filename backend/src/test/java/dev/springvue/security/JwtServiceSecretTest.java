package dev.springvue.security;

import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.config.YamlPropertiesFactoryBean;
import org.springframework.core.io.ClassPathResource;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatCode;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

class JwtServiceSecretTest {

    private static final String DEV_SECRET = secretIn("application-dev.yml");
    private static final String EXAMPLE_SECRET = secretIn("application-local.yml.example");

    @Test
    void devSecretIsRefusedOutsideDev() {
        assertThatThrownBy(() -> JwtService.requireUsableSecret(DEV_SECRET, false))
                .isInstanceOf(IllegalStateException.class)
                .hasMessageContaining("APP_JWT_SECRET")
                .hasMessageNotContaining(DEV_SECRET);
    }

    @Test
    void exampleFileSecretIsRefusedOutsideDev() {
        assertThatThrownBy(() -> JwtService.requireUsableSecret(EXAMPLE_SECRET, false))
                .isInstanceOf(IllegalStateException.class);
    }

    @Test
    void devSecretIsAllowedInDev() {
        assertThatCode(() -> JwtService.requireUsableSecret(DEV_SECRET, true)).doesNotThrowAnyException();
    }

    @Test
    void newSecretIsAllowedOutsideDev() {
        assertThatCode(() -> JwtService.requireUsableSecret("a-fresh-secret-nobody-has-published-yet", false))
                .doesNotThrowAnyException();
    }

    @Test
    void refusedListMatchesThePublishedFiles() {
        assertThat(JwtService.PUBLISHED_SECRETS).containsExactlyInAnyOrder(DEV_SECRET, EXAMPLE_SECRET);
    }

    private static String secretIn(String classpathFile) {
        YamlPropertiesFactoryBean yaml = new YamlPropertiesFactoryBean();
        yaml.setResources(new ClassPathResource(classpathFile));
        return yaml.getObject().getProperty("app.jwt.secret");
    }
}
