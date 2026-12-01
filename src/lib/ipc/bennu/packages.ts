/**
 * The project's Java packages — what every "where does the generated type go" field offers.
 *
 * Wire shapes mirror `crates/products/bennu/runtime/be/src/packages.rs`.
 */

import { bennu } from '../rpc';

/** A folder packages are relative to. */
export interface SourceRootInfo {
  /** Absolute, forward slashes. */
  path: string;
  /** The module, relative to the project root; empty for the root module. */
  module: string;
  /** A test source root. */
  test: boolean;
}

/** One package of one source root. */
export interface PackageInfo {
  /** Dotted, never empty. */
  name: string;
  /** The source root it is under (a {@link SourceRootInfo.path}). */
  root: string;
  /** The types in it; 0 for a folder still empty. */
  classes: number;
}

export interface ProjectPackages {
  /** Main roots first, then test roots. */
  roots: SourceRootInfo[];
  packages: PackageInfo[];
}

/** Every source root of the project and the packages under each, empty folders too.
 *  Wire: `bennu_project_packages`. */
export function projectPackages(root: string): Promise<ProjectPackages> {
  return bennu('bennu_project_packages', { args: { root } });
}
