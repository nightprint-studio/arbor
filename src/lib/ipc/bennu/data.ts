/**
 * What the code says about the project's data — the half of a data check the database cannot answer.
 */
import { bennu } from '../rpc';

/** A column an enum is stored in, read from the entities. */
export interface EnumColumn {
  table: string;
  column: string;
  /** Stored as its position (JPA's default): the values are numbers. */
  ordinal: boolean;
  /** `Entity.field`. */
  field: string;
}

export interface EnumColumns {
  /** The enum's constants, in order. */
  constants: string[];
  columns: EnumColumn[];
}

/** The constants of `enumName` and the columns its entities store it in. Wire: `bennu_enum_columns`. */
export function enumColumns(root: string, enumName: string): Promise<EnumColumns> {
  return bennu('bennu_enum_columns', { args: { root, enum: enumName } });
}
