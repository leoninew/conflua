package cn.preflite.conflua;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Minimal dependency-free JSON encoder/decoder for flat host profile records
 * and bridge payloads, keeping JVM unit tests independent from Android org.json stubs.
 */
final class SimpleJson {

    private SimpleJson() {}

    static String quote(String value) {
        if (value == null) {
            return "null";
        }
        StringBuilder out = new StringBuilder(value.length() + 2);
        out.append('"');
        for (int i = 0; i < value.length(); i++) {
            char ch = value.charAt(i);
            switch (ch) {
                case '"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                case '\b' -> out.append("\\b");
                case '\f' -> out.append("\\f");
                case '\n' -> out.append("\\n");
                case '\r' -> out.append("\\r");
                case '\t' -> out.append("\\t");
                case '<' -> out.append("\\u003c");
                case '>' -> out.append("\\u003e");
                case '\u2028' -> out.append("\\u2028");
                case '\u2029' -> out.append("\\u2029");
                default -> {
                    if (ch < 0x20) {
                        out.append(String.format("\\u%04x", (int) ch));
                    } else {
                        out.append(ch);
                    }
                }
            }
        }
        out.append('"');
        return out.toString();
    }

    static Map<String, Object> parseObject(String raw) {
        if (raw == null || raw.trim().isEmpty()) {
            return null;
        }
        Parser parser = new Parser(raw);
        parser.skipWhitespace();
        Map<String, Object> obj = parser.readObject();
        if (obj == null) {
            return null;
        }
        parser.skipWhitespace();
        return parser.isAtEnd() ? obj : null;
    }

    static List<Object> parseArray(String raw) {
        if (raw == null || raw.trim().isEmpty()) {
            return null;
        }
        Parser parser = new Parser(raw);
        parser.skipWhitespace();
        List<Object> array = parser.readArray();
        if (array == null) {
            return null;
        }
        parser.skipWhitespace();
        return parser.isAtEnd() ? array : null;
    }

    static List<Map<String, Object>> parseObjectArray(String raw) {
        List<Map<String, Object>> result = new ArrayList<>();
        if (raw == null || raw.trim().isEmpty()) {
            return result;
        }
        Parser parser = new Parser(raw);
        parser.skipWhitespace();
        if (!parser.consume('[')) {
            return result;
        }
        parser.skipWhitespace();
        if (parser.peek(']')) {
            return result;
        }
        while (true) {
            parser.skipWhitespace();
            Map<String, Object> obj = parser.readObject();
            if (obj == null) {
                return new ArrayList<>();
            }
            result.add(obj);
            parser.skipWhitespace();
            if (parser.consume(',')) {
                continue;
            }
            if (parser.consume(']')) {
                return result;
            }
            return new ArrayList<>();
        }
    }

    private static final class Parser {
        private final String text;
        private int pos;

        Parser(String text) {
            this.text = text;
        }

        void skipWhitespace() {
            while (pos < text.length() && Character.isWhitespace(text.charAt(pos))) {
                pos++;
            }
        }

        boolean isAtEnd() {
            return pos >= text.length();
        }

        boolean peek(char ch) {
            return pos < text.length() && text.charAt(pos) == ch;
        }

        boolean consume(char ch) {
            if (peek(ch)) {
                pos++;
                return true;
            }
            return false;
        }

        Map<String, Object> readObject() {
            if (!consume('{')) {
                return null;
            }
            Map<String, Object> map = new LinkedHashMap<>();
            skipWhitespace();
            if (consume('}')) {
                return map;
            }
            while (true) {
                skipWhitespace();
                String key = readString();
                if (key == null) {
                    return null;
                }
                skipWhitespace();
                if (!consume(':')) {
                    return null;
                }
                skipWhitespace();
                Object val = readValue();
                if (val == INVALID) {
                    return null;
                }
                map.put(key, val);
                skipWhitespace();
                if (consume(',')) {
                    continue;
                }
                if (consume('}')) {
                    return map;
                }
                return null;
            }
        }

        List<Object> readArray() {
            if (!consume('[')) {
                return null;
            }
            List<Object> list = new ArrayList<>();
            skipWhitespace();
            if (consume(']')) {
                return list;
            }
            while (true) {
                skipWhitespace();
                Object val = readValue();
                if (val == INVALID) {
                    return null;
                }
                list.add(val);
                skipWhitespace();
                if (consume(',')) {
                    continue;
                }
                if (consume(']')) {
                    return list;
                }
                return null;
            }
        }

        private static final Object INVALID = new Object();

        Object readValue() {
            if (pos >= text.length()) {
                return INVALID;
            }
            char ch = text.charAt(pos);
            if (ch == '{') {
                Map<String, Object> obj = readObject();
                return obj == null ? INVALID : obj;
            }
            if (ch == '[') {
                List<Object> arr = readArray();
                return arr == null ? INVALID : arr;
            }
            if (ch == '"') {
                String str = readString();
                return str == null ? INVALID : str;
            }
            if (ch == 't' && text.startsWith("true", pos)) {
                pos += 4;
                return Boolean.TRUE;
            }
            if (ch == 'f' && text.startsWith("false", pos)) {
                pos += 5;
                return Boolean.FALSE;
            }
            if (ch == 'n' && text.startsWith("null", pos)) {
                pos += 4;
                return null;
            }
            if (ch == '-' || (ch >= '0' && ch <= '9')) {
                int start = pos;
                if (ch == '-') pos++;
                while (pos < text.length() && Character.isDigit(text.charAt(pos))) pos++;
                if (pos < text.length() && text.charAt(pos) == '.') {
                    pos++;
                    while (pos < text.length() && Character.isDigit(text.charAt(pos))) pos++;
                }
                try {
                    String num = text.substring(start, pos);
                    if (num.contains(".")) {
                        return Double.valueOf(num);
                    }
                    return Long.valueOf(num);
                } catch (NumberFormatException error) {
                    return INVALID;
                }
            }
            return INVALID;
        }

        String readString() {
            if (!consume('"')) {
                return null;
            }
            StringBuilder sb = new StringBuilder();
            while (pos < text.length()) {
                char ch = text.charAt(pos++);
                if (ch == '"') {
                    return sb.toString();
                }
                if (ch == '\\') {
                    if (pos >= text.length()) {
                        return null;
                    }
                    char esc = text.charAt(pos++);
                    switch (esc) {
                        case '"', '\\', '/' -> sb.append(esc);
                        case 'b' -> sb.append('\b');
                        case 'f' -> sb.append('\f');
                        case 'n' -> sb.append('\n');
                        case 'r' -> sb.append('\r');
                        case 't' -> sb.append('\t');
                        case 'u' -> {
                            if (pos + 4 > text.length()) return null;
                            try {
                                sb.append((char) Integer.parseInt(text.substring(pos, pos + 4), 16));
                                pos += 4;
                            } catch (NumberFormatException error) {
                                return null;
                            }
                        }
                        default -> {
                            return null;
                        }
                    }
                } else {
                    sb.append(ch);
                }
            }
            return null;
        }
    }
}
