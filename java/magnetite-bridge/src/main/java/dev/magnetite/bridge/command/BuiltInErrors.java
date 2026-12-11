package dev.magnetite.bridge.command;

import com.mojang.brigadier.exceptions.BuiltInExceptionProvider;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import com.mojang.brigadier.exceptions.Dynamic2CommandExceptionType;
import com.mojang.brigadier.exceptions.DynamicCommandExceptionType;
import com.mojang.brigadier.exceptions.SimpleCommandExceptionType;
import net.kyori.adventure.text.Component;

/** Brigadier parse errors as translatable components, like vanilla BrigadierExceptions. */
final class BuiltInErrors implements BuiltInExceptionProvider {

    private static volatile boolean installed;

    private BuiltInErrors() {
    }

    /** Makes Brigadier use these errors, once per JVM. */
    static void install() {
        if (!installed) {
            installed = true;
            CommandSyntaxException.BUILT_IN_EXCEPTIONS = new BuiltInErrors();
        }
    }

    private static ComponentMessages.ComponentMessage tr(String key, Object... args) {
        Component[] parts = new Component[args.length];
        for (int i = 0; i < args.length; i++) {
            parts[i] = Component.text(String.valueOf(args[i]));
        }
        return new ComponentMessages.ComponentMessage(Component.translatable(key, parts));
    }

    private static Dynamic2CommandExceptionType range(String key) {
        return new Dynamic2CommandExceptionType((found, bound) -> tr(key, bound, found));
    }

    private static DynamicCommandExceptionType one(String key) {
        return new DynamicCommandExceptionType(value -> tr(key, value));
    }

    private static SimpleCommandExceptionType simple(String key) {
        return new SimpleCommandExceptionType(tr(key));
    }

    private static final Dynamic2CommandExceptionType DOUBLE_LOW = range("argument.double.low");
    private static final Dynamic2CommandExceptionType DOUBLE_BIG = range("argument.double.big");
    private static final Dynamic2CommandExceptionType FLOAT_LOW = range("argument.float.low");
    private static final Dynamic2CommandExceptionType FLOAT_BIG = range("argument.float.big");
    private static final Dynamic2CommandExceptionType INT_LOW = range("argument.integer.low");
    private static final Dynamic2CommandExceptionType INT_BIG = range("argument.integer.big");
    private static final Dynamic2CommandExceptionType LONG_LOW = range("argument.long.low");
    private static final Dynamic2CommandExceptionType LONG_BIG = range("argument.long.big");
    private static final DynamicCommandExceptionType LITERAL = one("argument.literal.incorrect");
    private static final SimpleCommandExceptionType QUOTE_START = simple("parsing.quote.expected.start");
    private static final SimpleCommandExceptionType QUOTE_END = simple("parsing.quote.expected.end");
    private static final DynamicCommandExceptionType ESCAPE = one("parsing.quote.escape");
    private static final DynamicCommandExceptionType BOOL_INVALID = one("parsing.bool.invalid");
    private static final DynamicCommandExceptionType INT_INVALID = one("parsing.int.invalid");
    private static final SimpleCommandExceptionType INT_EXPECTED = simple("parsing.int.expected");
    private static final DynamicCommandExceptionType LONG_INVALID = one("parsing.long.invalid");
    private static final SimpleCommandExceptionType LONG_EXPECTED = simple("parsing.long.expected");
    private static final DynamicCommandExceptionType DOUBLE_INVALID = one("parsing.double.invalid");
    private static final SimpleCommandExceptionType DOUBLE_EXPECTED = simple("parsing.double.expected");
    private static final DynamicCommandExceptionType FLOAT_INVALID = one("parsing.float.invalid");
    private static final SimpleCommandExceptionType FLOAT_EXPECTED = simple("parsing.float.expected");
    private static final SimpleCommandExceptionType BOOL_EXPECTED = simple("parsing.bool.expected");
    private static final DynamicCommandExceptionType SYMBOL = one("parsing.expected");
    private static final SimpleCommandExceptionType UNKNOWN_COMMAND = simple("command.unknown.command");
    private static final SimpleCommandExceptionType UNKNOWN_ARGUMENT = simple("command.unknown.argument");
    private static final SimpleCommandExceptionType SEPARATOR = simple("command.expected.separator");
    private static final DynamicCommandExceptionType PARSE = one("command.exception");

    @Override
    public Dynamic2CommandExceptionType doubleTooLow() {
        return DOUBLE_LOW;
    }

    @Override
    public Dynamic2CommandExceptionType doubleTooHigh() {
        return DOUBLE_BIG;
    }

    @Override
    public Dynamic2CommandExceptionType floatTooLow() {
        return FLOAT_LOW;
    }

    @Override
    public Dynamic2CommandExceptionType floatTooHigh() {
        return FLOAT_BIG;
    }

    @Override
    public Dynamic2CommandExceptionType integerTooLow() {
        return INT_LOW;
    }

    @Override
    public Dynamic2CommandExceptionType integerTooHigh() {
        return INT_BIG;
    }

    @Override
    public Dynamic2CommandExceptionType longTooLow() {
        return LONG_LOW;
    }

    @Override
    public Dynamic2CommandExceptionType longTooHigh() {
        return LONG_BIG;
    }

    @Override
    public DynamicCommandExceptionType literalIncorrect() {
        return LITERAL;
    }

    @Override
    public SimpleCommandExceptionType readerExpectedStartOfQuote() {
        return QUOTE_START;
    }

    @Override
    public SimpleCommandExceptionType readerExpectedEndOfQuote() {
        return QUOTE_END;
    }

    @Override
    public DynamicCommandExceptionType readerInvalidEscape() {
        return ESCAPE;
    }

    @Override
    public DynamicCommandExceptionType readerInvalidBool() {
        return BOOL_INVALID;
    }

    @Override
    public DynamicCommandExceptionType readerInvalidInt() {
        return INT_INVALID;
    }

    @Override
    public SimpleCommandExceptionType readerExpectedInt() {
        return INT_EXPECTED;
    }

    @Override
    public DynamicCommandExceptionType readerInvalidLong() {
        return LONG_INVALID;
    }

    @Override
    public SimpleCommandExceptionType readerExpectedLong() {
        return LONG_EXPECTED;
    }

    @Override
    public DynamicCommandExceptionType readerInvalidDouble() {
        return DOUBLE_INVALID;
    }

    @Override
    public SimpleCommandExceptionType readerExpectedDouble() {
        return DOUBLE_EXPECTED;
    }

    @Override
    public DynamicCommandExceptionType readerInvalidFloat() {
        return FLOAT_INVALID;
    }

    @Override
    public SimpleCommandExceptionType readerExpectedFloat() {
        return FLOAT_EXPECTED;
    }

    @Override
    public SimpleCommandExceptionType readerExpectedBool() {
        return BOOL_EXPECTED;
    }

    @Override
    public DynamicCommandExceptionType readerExpectedSymbol() {
        return SYMBOL;
    }

    @Override
    public SimpleCommandExceptionType dispatcherUnknownCommand() {
        return UNKNOWN_COMMAND;
    }

    @Override
    public SimpleCommandExceptionType dispatcherUnknownArgument() {
        return UNKNOWN_ARGUMENT;
    }

    @Override
    public SimpleCommandExceptionType dispatcherExpectedArgumentSeparator() {
        return SEPARATOR;
    }

    @Override
    public DynamicCommandExceptionType dispatcherParseException() {
        return PARSE;
    }
}
