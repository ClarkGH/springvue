package dev.springvue.web;

import dev.springvue.web.validation.TodoTitle;

/** Both fields optional: null means "leave it as is". A blank title is a 400, not ignored. */
public record UpdateTodoRequest(@TodoTitle(required = false) String title, Boolean completed) {
}
