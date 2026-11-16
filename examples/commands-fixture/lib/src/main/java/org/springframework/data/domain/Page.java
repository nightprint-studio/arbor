package org.springframework.data.domain;

import java.util.List;

/** A stand-in for Spring Data's type of the same name. */
public interface Page<T> {
    List<T> getContent();

    long getTotalElements();

    static <T> Page<T> of(List<T> content) {
        return new Page<>() {
            @Override
            public List<T> getContent() {
                return content;
            }

            @Override
            public long getTotalElements() {
                return content.size();
            }
        };
    }
}
