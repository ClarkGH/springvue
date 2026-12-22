package dev.springvue;

import org.junit.jupiter.api.Test;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.boot.test.context.SpringBootTest;
import org.springframework.boot.webmvc.test.autoconfigure.AutoConfigureMockMvc;
import org.springframework.context.annotation.Import;
import org.springframework.http.MediaType;
import org.springframework.test.context.ActiveProfiles;
import org.springframework.test.web.servlet.MockMvc;
import org.springframework.web.servlet.handler.SimpleUrlHandlerMapping;
import org.springframework.web.servlet.resource.CachingResourceResolver;
import org.springframework.web.servlet.resource.ResourceHttpRequestHandler;

import static org.assertj.core.api.Assertions.assertThat;
import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.content;
import static org.springframework.test.web.servlet.result.MockMvcResultMatchers.status;

@SpringBootTest
@AutoConfigureMockMvc
@ActiveProfiles("test")
@Import(TestcontainersConfiguration.class)
class SpaServingTest {

    @Autowired
    private MockMvc mvc;

    @Autowired
    private SimpleUrlHandlerMapping resourceHandlerMapping;

    @Test
    void missingFileIs404ProblemNotThePage() throws Exception {
        mvc.perform(get("/assets/missing-chunk.js"))
                .andExpect(status().isNotFound())
                .andExpect(content().contentTypeCompatibleWith(MediaType.APPLICATION_PROBLEM_JSON));
    }

    @Test
    void resolvedPathsAreNotCached() {
        ResourceHttpRequestHandler handler = (ResourceHttpRequestHandler) resourceHandlerMapping.getUrlMap().get("/**");

        assertThat(handler.getResourceResolvers()).noneMatch(r -> r instanceof CachingResourceResolver);
    }
}
