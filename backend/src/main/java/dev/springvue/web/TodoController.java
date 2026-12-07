package dev.springvue.web;

import dev.springvue.security.AuthUser;
import dev.springvue.service.TodoService;
import jakarta.validation.Valid;
import org.springframework.http.HttpStatus;
import org.springframework.security.core.annotation.AuthenticationPrincipal;
import org.springframework.web.bind.annotation.*;

import java.util.List;

@RestController
@RequestMapping("/api/todos")
public class TodoController {

    private final TodoService todos;

    public TodoController(TodoService todos) {
        this.todos = todos;
    }

    @GetMapping
    public List<TodoDto> list(@AuthenticationPrincipal AuthUser user) {
        return todos.list(user.id()).stream().map(TodoDto::from).toList();
    }

    @PostMapping
    @ResponseStatus(HttpStatus.CREATED)
    public TodoDto create(@Valid @RequestBody CreateTodoRequest request, @AuthenticationPrincipal AuthUser user) {
        return TodoDto.from(todos.create(user.id(), request.title()));
    }

    // Named explicitly: Spring 7.1.0 looks names up lazily with a race, and the first concurrent
    // calls to a handler could get a 500 ("parameter name information not available").
    @GetMapping("/{id}")
    public TodoDto get(@PathVariable("id") Long id, @AuthenticationPrincipal AuthUser user) {
        return TodoDto.from(todos.get(user.id(), id));
    }

    @PutMapping("/{id}")
    public TodoDto update(@PathVariable("id") Long id, @Valid @RequestBody UpdateTodoRequest request,
                          @AuthenticationPrincipal AuthUser user) {
        return TodoDto.from(todos.update(user.id(), id, request.title(), request.completed()));
    }

    @DeleteMapping("/{id}")
    @ResponseStatus(HttpStatus.NO_CONTENT)
    public void delete(@PathVariable("id") Long id, @AuthenticationPrincipal AuthUser user) {
        todos.delete(user.id(), id);
    }
}
