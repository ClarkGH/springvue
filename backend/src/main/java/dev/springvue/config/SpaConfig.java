package dev.springvue.config;

import org.springframework.context.annotation.Configuration;
import org.springframework.core.io.Resource;
import org.springframework.web.servlet.config.annotation.ResourceHandlerRegistry;
import org.springframework.web.servlet.config.annotation.WebMvcConfigurer;
import org.springframework.web.servlet.resource.PathResourceResolver;

import java.io.IOException;

/**
 * Serves the Vue SPA: static assets from /, and any non-API path falls back to index.html
 * for client-side routing. Only active when static files exist (e.g. frontend built into
 * src/main/resources/static/).
 */
@Configuration
public class SpaConfig implements WebMvcConfigurer {

    @Override
    public void addResourceHandlers(ResourceHandlerRegistry registry) {
        // No cache: it keeps an entry per resolved path, and the fallback resolves every made-up URL.
        registry.addResourceHandler("/**")
                .addResourceLocations("classpath:/static/")
                .resourceChain(false)
                .addResolver(new SpaFallbackResolver());
    }

    static class SpaFallbackResolver extends PathResourceResolver {

        @Override
        protected Resource getResource(String resourcePath, Resource location) throws IOException {
            String path = resourcePath.startsWith("/") ? resourcePath.substring(1) : resourcePath;
            if (path.equals("api") || path.startsWith("api/")) {
                return null;
            }
            Resource resource = super.getResource(path, location);
            if (resource != null || looksLikeAFile(path)) {
                return resource;
            }
            // A jar built without the frontend has no index.html: 404 rather than a 500.
            return super.getResource("index.html", location);
        }

        // Missing files like /assets/old.js get a 404, not the page; client routes have no dot.
        private static boolean looksLikeAFile(String path) {
            return path.substring(path.lastIndexOf('/') + 1).contains(".");
        }
    }
}
