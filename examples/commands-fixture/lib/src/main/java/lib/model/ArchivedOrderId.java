package lib.model;

/** The composite key of an archived order: the order and its year. */
public class ArchivedOrderId {
    private Long idord;
    private Integer anno;

    public Long getIdord() { return idord; }
    public Integer getAnno() { return anno; }
}
