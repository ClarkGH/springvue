package dev.springvue.config;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;
import org.springframework.core.io.FileSystemResource;
import org.springframework.core.io.Resource;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import static org.assertj.core.api.Assertions.assertThat;

class SpaFallbackResolverTest {

    private final SpaConfig.SpaFallbackResolver resolver = new SpaConfig.SpaFallbackResolver();

    @TempDir
    private Path staticDir;

    private Resource location() {
        // createRelative needs the trailing slash to resolve inside the folder.
        return new FileSystemResource(staticDir.toString() + "/");
    }

    @Test
    void existingAssetIsServed() throws IOException {
        Files.writeString(staticDir.resolve("index.html"), "<html>");
        Files.createDirectory(staticDir.resolve("assets"));
        Files.writeString(staticDir.resolve("assets/app.js"), "js");

        Resource resource = resolver.getResource("assets/app.js", location());

        assertThat(resource.getFilename()).isEqualTo("app.js");
    }

    @Test
    void clientRouteFallsBackToIndex() throws IOException {
        Files.writeString(staticDir.resolve("index.html"), "<html>");

        Resource resource = resolver.getResource("unfunny", location());

        assertThat(resource.getFilename()).isEqualTo("index.html");
    }

    @Test
    void clientRouteWithoutBuiltFrontendIsNotFound() throws IOException {
        assertThat(resolver.getResource("unfunny", location())).isNull();
        assertThat(resolver.getResource("", location())).isNull();
    }

    @Test
    void apiPathsNeverFallBack() throws IOException {
        Files.writeString(staticDir.resolve("index.html"), "<html>");

        assertThat(resolver.getResource("api", location())).isNull();
        assertThat(resolver.getResource("api/todos", location())).isNull();
    }
}
