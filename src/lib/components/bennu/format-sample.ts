/**
 * The snippets the formatter settings page formats — one per topic, so every option has something in
 * front of it that it changes. Each is written *unformatted on purpose* — mixed indentation, cramped and
 * loose spacing, braces both ways, lines past the margin, one-per-line and all-on-one-line lists side by
 * side — because a sample that already looks formatted shows nothing when an option flips.
 *
 * The page picks the topic that matches the option group open (`sampleForGroup`), and the preview's own
 * tabs switch to any other.
 */
import type { FormatGroupId } from './format-options';

export type FormatSampleId = 'class' | 'methods' | 'flow' | 'functional';

export interface FormatSample {
  id: FormatSampleId;
  label: string;
  source: string;
}

/** Package, imports, annotations, Javadoc, and every kind of member a class lines up. */
const CLASS = `package it.comune.gestionale.core.service;
import java.util.List;
import static org.junit.Assert.assertEquals;
import org.springframework.stereotype.Service;
import java.util.stream.Collectors;
import javax.inject.Inject;
import com.acme.model.Bando;
import org.springframework.beans.factory.annotation.Value;
import com.acme.model.Stato;
/**
 * Closes the calls that expired.
   * Runs once a night and never touches a call that is still open, whatever its deadline says about it.
 */
@Service @Transactional
public class BandoService implements Closeable, Serializable {
  private static final int MAX_TENTATIVI = 3;
  private static final Logger log = LoggerFactory.getLogger(BandoService.class);
  private int eseguiti;
  private LocalDate ultimaChiusura;
  @Autowired
  private BandoDao dao;
  @Value("\${bandi.notifica}") private String destinatario;
  @Inject private Notifiche notifiche;
  private boolean attivo = true;
  //keeps the last run
  public BandoService(BandoDao dao, Notifiche notifiche) {
    this.dao = dao;
    this.notifiche = notifiche;
  }
  public int totale() {
    return dao.count();
  }
  @Override public void close() { dao.close(); }

  enum Esito {
    CHIUSO, PROROGATO, ANNULLATO
  }
}
`;

/** Signatures: long and short parameter lists, written on one line and one per line, `throws` and clauses. */
const METHODS = `package it.comune.gestionale.core.service;

public class BandoQuery extends AbstractQuery<Bando> implements Paginabile<Bando>, Ordinabile<Bando>, Serializable {

    public List<String> titoliScaduti(Long idUtente, String filtro, boolean soloAperti, int massimo, Comparator<Bando> ordine) throws IOException, SQLException {
        return List.of();
    }

    public Bando trova(
            Long id,
            boolean conAllegati) {
        return dao.find(id, conAllegati);
    }

    public Page<Bando> cerca(String testo, Pageable pagina) {
        return dao.search(testo,
            pagina);
    }

    int size() { return righe.size(); }

    public boolean isVuoto()
    {
        return righe.isEmpty();
    }

    public Report riepilogo(LocalDate dal, LocalDate al) {
        return reportService.genera(idEnte, dal, al, Formato.PDF, Lingua.ITALIANO, true, utenteCorrente.getUsername());
    }
}
`;

/** Conditions and loops with and without braces, else-if, try, switch, ternaries, long conditions. */
const FLOW = `package it.comune.gestionale.core.service;

public class Chiusure {

  public int chiudi(List<Bando> bandi, String filtro, boolean soloAperti, int massimo) {
        if(bandi==null) return 0;
    if (filtro == null) {
      filtro = "";
    }
    if (soloAperti)
        log.debug("solo aperti");
    else {
        log.debug("tutti");
    }
    for (Bando b : bandi) {
      b.verifica();
    }
    for (Bando b : bandi) b.notifica();
    while (coda.hasNext()) coda.next().chiudi();
    String etichetta = soloAperti ? "aperti" : filtro != null ? filtro : "tutti";
    if (massimo > 0 && !bandi.isEmpty() && filtro != null && filtro.length() > 3 && soloAperti || massimo > LIMITE_ASSOLUTO)
    {
      log.info("Chiusura di {} bandi per {}", bandi.size(), etichetta);
    }
    else if (massimo == 0) {
      return 0;
    }
    else
    {
      return -1;
    }
    try {
      dao.salvaTutti(bandi);
    } catch (DataAccessException e) {
      log.error("Salvataggio fallito", e);
    }
    finally {
      dao.flush();
    }
    switch(massimo){
      case 0:
        bandi.clear();
        break;
      default:
        bandi = bandi.subList(0,Math.min(massimo,bandi.size()));
    }
    return bandi.size();
  }
}
`;

/** Stream chains short and long, lambdas as blocks and as expressions, a builder, long argument lists. */
const FUNCTIONAL = `package it.comune.gestionale.core.service;

public class Elaborazioni {

    public List<String> titoli(List<Bando> bandi) {
        List<String> titoli = bandi.stream().filter(b->b.getScadenza().isBefore(LocalDate.now())).map(Bando::getTitolo).sorted().collect(Collectors.toList());
        List<Bando> aperti = bandi.stream()
            .filter(Bando::isAperto)
            .toList();
        String primo = titoli.stream().findFirst().orElse("");
        bandi.forEach(b -> {
            log.info("Bando {}", b.getId());
        });
        Map<Long, Bando> perId = bandi.stream().collect(Collectors.toMap(b -> {
            return b.getId();
        }, b -> b));
        Runnable pulizia = () -> { cache.clear(); };
        bandi.removeIf(b -> {
            if (b.isAnnullato()) return true;
            return b.getAllegati().isEmpty();
        });
        Notifica n = Notifica.builder().destinatario(utente.getEmail()).oggetto("Bando chiuso").corpo(testo).allegati(allegati).build();
        int[] soglie = {10,20,30,40,50};
        String messaggio = "Il bando " + bando.getTitolo() + " è stato chiuso il " + LocalDate.now() + " da " + utente.getUsername();
        return titoli;
    }
}
`;

export const FORMAT_SAMPLES: FormatSample[] = [
  { id: 'class', label: 'Class & fields', source: CLASS },
  { id: 'methods', label: 'Methods', source: METHODS },
  { id: 'flow', label: 'Control flow', source: FLOW },
  { id: 'functional', label: 'Streams & lambdas', source: FUNCTIONAL },
];

/** The snippet that shows what an option group changes. */
const BY_GROUP: Record<FormatGroupId, FormatSampleId> = {
  indentation: 'flow',
  blank_lines: 'class',
  braces: 'flow',
  spacing: 'flow',
  wrapping: 'methods',
  imports: 'class',
  annotations: 'class',
  comments: 'class',
  file: 'class',
  behaviour: 'class',
};

export function sampleForGroup(group: FormatGroupId): FormatSampleId {
  return BY_GROUP[group];
}

export function sampleSource(id: FormatSampleId): string {
  return (FORMAT_SAMPLES.find((s) => s.id === id) ?? FORMAT_SAMPLES[0]).source;
}
