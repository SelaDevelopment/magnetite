package dev.magnetite.api.threading;

import java.lang.annotation.Documented;
import java.lang.annotation.ElementType;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.annotation.Target;

/** Marks a listener class or event handler as safe for tile workers. It has no effect yet. */
@Documented
@Retention(RetentionPolicy.RUNTIME)
@Target({ElementType.TYPE, ElementType.METHOD})
public @interface ParallelSafe {

    /** Whether the annotated handler may run on tile workers. */
    boolean value() default true;
}
