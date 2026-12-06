package dev.springvue.service;

public class TodoLimitException extends RuntimeException {

    public TodoLimitException() {
        super("You can have at most " + TodoService.MAX_TODOS_PER_USER + " todos.");
    }
}
