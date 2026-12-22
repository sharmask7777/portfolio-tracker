import PortfolioSpec.Generated.SecurityCatalog

namespace PortfolioSpec.Security

open PortfolioSpec.Xray
open PortfolioSpec.Generated.SecurityCatalog

set_option maxRecDepth 100000

/-- Catalog integrity implies every entry has non-empty identifiers; the
uniqueness conjuncts are checked concretely on the generated catalog below. -/
theorem catalogIntegrity_fields_nonempty (catalog : List CatalogEntry) (minCount : Nat)
    (h : catalogIntegrity catalog minCount = true) :
    catalog.all (fun entry =>
      !entry.isin.isEmpty && !entry.symbol.isEmpty &&
        !entry.name.isEmpty && !entry.sector.isEmpty) = true := by
  unfold catalogIntegrity at h
  simp only [Bool.and_eq_true] at h
  exact h.1.1.1.2

/-- Generated-catalog identifiers are unique, so resolver precedence can never
pick between two different securities that share an ISIN. -/
theorem catalog_isins_unique : sebiTopEquities.map (·.isin) |>.Nodup := by decide

/-- Generated-catalog trading symbols are unique. -/
theorem catalog_symbols_unique : sebiTopEquities.map (·.symbol) |>.Nodup := by decide

/-- The generated catalog satisfies the production integrity predicate. -/
theorem catalog_integrity : catalogIntegrity sebiTopEquities 100 = true := by decide

end PortfolioSpec.Security
