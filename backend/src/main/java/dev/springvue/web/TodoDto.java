package dev.springvue.web;

import dev.springvue.entity.Todo;

import java.time.Instant;

public record TodoDto(Long id, String title, boolean completed, Instant createdAt) {

    public static TodoDto from(Todo todo) {
        return new TodoDto(todo.getId(), todo.getTitle(), todo.isCompleted(), todo.getCreatedAt());
    }
}
