package dev.springvue.service;

/** No such todo for this user. A todo owned by someone else is reported the same way. */
public class TodoNotFoundException extends RuntimeException {

    public TodoNotFoundException() {
        super("Todo not found");
    }
}
