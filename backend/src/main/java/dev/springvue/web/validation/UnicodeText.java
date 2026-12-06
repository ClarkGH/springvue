package dev.springvue.web.validation;

import java.util.regex.Pattern;

/** Trimming that matches Rust's {@code str::trim}: every Unicode White_Space character, U+00A0 included. */
public final class UnicodeText {

    // String.trim(), strip() and isBlank() all miss the non-breaking space.
    private static final Pattern EDGE_WHITESPACE = Pattern.compile("^\\p{IsWhite_Space}+|\\p{IsWhite_Space}+$");

    private UnicodeText() {
    }

    public static String trim(String text) {
        return EDGE_WHITESPACE.matcher(text).replaceAll("");
    }

    public static int codePoints(String text) {
        return text.codePointCount(0, text.length());
    }
}
