package dev.springvue.web;

import dev.springvue.web.validation.TodoTitle;

public record CreateTodoRequest(@TodoTitle String title) {
}
