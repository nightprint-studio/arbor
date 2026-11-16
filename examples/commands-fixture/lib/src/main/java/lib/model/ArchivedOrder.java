package lib.model;

/** An archived order as the library maps it: private fields, an embedded id, getters only. */
public class ArchivedOrder {
    private ArchivedOrderId id;
    private String note;

    public ArchivedOrderId getId() { return id; }
    public String getNote() { return note; }
}
