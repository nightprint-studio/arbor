package shop.filter;

import lombok.Builder;
import lombok.Getter;

@Getter
@Builder
public class OrderUserFilter {
    private String username;
}
