package dev.springvue.web.validation;

import java.util.regex.Pattern;

/** Trimming that matches Rust's {@code str::trim}: every Unicode White_Space character, U+00A0 included. */
public final class UnicodeText {

    // String.trim(), strip() and isBlank() all miss the non-breaking space.
    private static final Pattern WHITE_SPACE = Pattern.compile("\\p{IsWhite_Space}");

    private UnicodeText() {
    }

    // Walks in from both ends instead of one regex: "\s+$" retries from every position in an inner
    // run of spaces, which took 3.4 s of CPU for a 16 KB title.
    public static String trim(String text) {
        int start = 0;
        int end = text.length();
        while (start < end && isWhiteSpace(text.codePointAt(start))) {
            start += Character.charCount(text.codePointAt(start));
        }
        while (end > start && isWhiteSpace(text.codePointBefore(end))) {
            end -= Character.charCount(text.codePointBefore(end));
        }
        return text.substring(start, end);
    }

    private static boolean isWhiteSpace(int codePoint) {
        return WHITE_SPACE.matcher(Character.toString(codePoint)).matches();
    }

    public static boolean containsNul(String text) {
        return text.indexOf('\0') >= 0;
    }

    /** Half of a two-char character, such as a cut-off emoji. JSON escapes can carry one; UTF-8 can't. */
    public static boolean containsUnpairedSurrogate(String text) {
        return text.codePoints().anyMatch(c -> c >= Character.MIN_SURROGATE && c <= Character.MAX_SURROGATE);
    }

    public static int codePoints(String text) {
        return text.codePointCount(0, text.length());
    }
}
