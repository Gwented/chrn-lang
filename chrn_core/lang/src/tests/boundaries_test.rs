use chrn_utils::intern::{self, UTF8Tag};

use crate::types::boundaries::{TypeBoundaryFlags, TypeDomainFlags};

#[test]
fn arithmetic_boundaries_match_their_operators() {
    let cases = [
        (
            TypeBoundaryFlags::ADD,
            TypeDomainFlags::ADD,
            intern::INTERNED_ADD,
            "+",
            TypeDomainFlags::NUMERIC_DOMAIN | TypeDomainFlags::STR,
        ),
        (
            TypeBoundaryFlags::SUB,
            TypeDomainFlags::SUB,
            intern::INTERNED_SUB,
            "-",
            TypeDomainFlags::NUMERIC_DOMAIN,
        ),
        (
            TypeBoundaryFlags::MULT,
            TypeDomainFlags::MULT,
            intern::INTERNED_MULT,
            "*",
            TypeDomainFlags::NUMERIC_DOMAIN,
        ),
        (
            TypeBoundaryFlags::DIV,
            TypeDomainFlags::DIV,
            intern::INTERNED_DIV,
            "/",
            TypeDomainFlags::NUMERIC_DOMAIN,
        ),
    ];

    for (boundary, domain_flag, name_id, operator, domain) in cases {
        assert_eq!(boundary.name_id(), Some(name_id.into_tagged::<UTF8Tag>()));
        assert_eq!(boundary.domain(), domain, "{operator}");
        let classified = domain_flag.to_fmt();
        assert_eq!(classified.to_string(), operator);
        assert_eq!(boundary.to_fmt_lowest(), classified);
        assert_eq!(boundary.to_fmt_highest(), classified);
        assert_eq!(boundary.to_fmt_vec(), vec![classified]);
    }
}
