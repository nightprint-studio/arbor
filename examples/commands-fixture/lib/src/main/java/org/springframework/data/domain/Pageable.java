package org.springframework.data.domain;

/** A stand-in for Spring Data's type of the same name, so the fixture needs no Spring jar. */
public interface Pageable {
    int getPageNumber();

    int getPageSize();

    static Pageable unpaged() {
        return of(0, Integer.MAX_VALUE);
    }

    static Pageable of(int page, int size) {
        return new Pageable() {
            @Override
            public int getPageNumber() {
                return page;
            }

            @Override
            public int getPageSize() {
                return size;
            }
        };
    }
}
