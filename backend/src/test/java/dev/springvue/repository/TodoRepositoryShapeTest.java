package dev.springvue.repository;

import dev.springvue.web.TodoController;
import org.junit.jupiter.api.Test;
import org.springframework.data.repository.CrudRepository;
import org.springframework.data.repository.ListCrudRepository;
import org.springframework.data.repository.PagingAndSortingRepository;

import java.lang.reflect.Method;
import java.lang.reflect.Parameter;
import java.util.Arrays;

import static org.assertj.core.api.Assertions.assertThat;

/** Fails if someone adds a way to load or delete a todo without its owner's id. */
class TodoRepositoryShapeTest {

    @Test
    void repositoryHasNoInheritedUnscopedMethods() {
        assertThat(CrudRepository.class.isAssignableFrom(TodoRepository.class)).isFalse();
        assertThat(ListCrudRepository.class.isAssignableFrom(TodoRepository.class)).isFalse();
        assertThat(PagingAndSortingRepository.class.isAssignableFrom(TodoRepository.class)).isFalse();
    }

    @Test
    void everyQueryTakesTheUserId() {
        for (Method method : TodoRepository.class.getMethods()) {
            if (method.getName().equals("save")) {
                continue;
            }
            assertThat(Arrays.stream(method.getParameters()).map(Parameter::getName))
                    .as(method.getName())
                    .contains("userId");
        }
    }

    @Test
    void controllerCannotReachTheRepository() {
        assertThat(Arrays.stream(TodoController.class.getDeclaredFields()).map(f -> f.getType()))
                .doesNotContain((Class) TodoRepository.class);
    }
}
