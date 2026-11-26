package shop.model;

/** Each state carries the code the database stores: a command names a state by it as well (`ordini bz7`). */
public enum OrderState {
    BOZZA("BZ7"),
    INVIATO("IN7"),
    SCADUTO("SC7"),
    CHIUSO("CH7"),
    ARCHIVIATO("AR7");

    private final String code;

    OrderState(String code) {
        this.code = code;
    }

    public String getCode() {
        return code;
    }
}
