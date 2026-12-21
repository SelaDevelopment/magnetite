package dev.magnetite.bridge.nbt;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import java.math.BigDecimal;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/** Turns the JSON of data files into NBT values and back. */
public final class JsonNbt {

    private JsonNbt() {
    }

    /** The NBT value of a JSON value. Whole numbers become ints and others floats. */
    public static Object of(JsonElement json) {
        if (json instanceof JsonObject object) {
            Map<String, Object> out = Nbt.compound();
            object.asMap().forEach((key, value) -> out.put(key, of(value)));
            return out;
        }
        if (json instanceof JsonArray array) {
            List<Object> out = new ArrayList<>();
            array.forEach(value -> out.add(of(value)));
            return out;
        }
        JsonPrimitive value = json.getAsJsonPrimitive();
        if (value.isBoolean()) {
            return value.getAsBoolean();
        }
        if (!value.isNumber()) {
            return value.getAsString();
        }
        BigDecimal number = value.getAsBigDecimal();
        boolean whole = value.getAsString().indexOf('.') < 0 && number.stripTrailingZeros().scale() <= 0;
        return whole ? (Object) number.intValue() : (Object) number.floatValue();
    }

    /** The JSON value of an NBT value. Bytes are flags. */
    public static JsonElement back(Object nbt) {
        return switch (nbt) {
            case Map<?, ?> map -> {
                JsonObject out = new JsonObject();
                map.forEach((key, value) -> out.add(String.valueOf(key), back(value)));
                yield out;
            }
            case List<?> list -> {
                JsonArray out = new JsonArray();
                list.forEach(value -> out.add(back(value)));
                yield out;
            }
            case Byte flag -> new JsonPrimitive(flag != 0);
            case Boolean flag -> new JsonPrimitive(flag);
            case Number number -> new JsonPrimitive(number);
            default -> new JsonPrimitive(String.valueOf(nbt));
        };
    }
}
