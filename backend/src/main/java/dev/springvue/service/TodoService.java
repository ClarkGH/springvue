package dev.springvue.service;

import dev.springvue.entity.Todo;
import dev.springvue.repository.TodoRepository;
import dev.springvue.web.validation.UnicodeText;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

import java.util.List;

/** Every method takes the owner's id, so there's no way to reach another user's todo. */
@Service
public class TodoService {

    /** S6: stops one account filling the disk or making its list huge. */
    public static final int MAX_TODOS_PER_USER = 1000;

    private final TodoRepository todos;

    public TodoService(TodoRepository todos) {
        this.todos = todos;
    }

    @Transactional(readOnly = true)
    public List<Todo> list(Long userId) {
        return todos.findByUserIdOrderByCreatedAtDesc(userId);
    }

    @Transactional(readOnly = true)
    public Todo get(Long userId, Long id) {
        return todos.findByIdAndUserId(id, userId).orElseThrow(TodoNotFoundException::new);
    }

    @Transactional
    public Todo create(Long userId, String title) {
        // Creates at the same moment can all pass at 999, at most one per pooled connection (1,009 with
        // a pool of 10). Close enough for this purpose.
        if (todos.countByUserId(userId) >= MAX_TODOS_PER_USER) {
            throw new TodoLimitException();
        }
        Todo todo = new Todo();
        todo.setUserId(userId);
        todo.setTitle(UnicodeText.trim(title));
        todo.setCompleted(false);
        return todos.save(todo);
    }

    /** Null arguments mean "leave as is". Titles are already validated; this only trims. */
    @Transactional
    public Todo update(Long userId, Long id, String title, Boolean completed) {
        Todo todo = get(userId, id);
        if (title != null) {
            todo.setTitle(UnicodeText.trim(title));
        }
        if (completed != null) {
            todo.setCompleted(completed);
        }
        return todos.save(todo);
    }

    @Transactional
    public void delete(Long userId, Long id) {
        if (todos.deleteByIdAndUserId(id, userId) == 0) {
            throw new TodoNotFoundException();
        }
    }
}
