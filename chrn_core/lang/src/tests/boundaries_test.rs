use chrn_utils::intern::{self, UTF8Tag};

use crate::{
    chrn_classified::ChrnClassified,
    types::boundaries::{TypeBoundaryFlags, TypeDomainFlags},
};

#[test]
fn arithmetic_boundaries_use_dedicated_names() {
    let cases = [
        (
            TypeBoundaryFlags::ADD,
            TypeDomainFlags::ADD,
            intern::INTERNED_ADD,
            ChrnClassified::Add,
            "Add",
            TypeDomainFlags::NUMERIC_DOMAIN | TypeDomainFlags::STR,
        ),
        (
            TypeBoundaryFlags::SUB,
            TypeDomainFlags::SUB,
            intern::INTERNED_SUB,
            ChrnClassified::Sub,
            "Sub",
            TypeDomainFlags::NUMERIC_DOMAIN,
        ),
        (
            TypeBoundaryFlags::MULT,
            TypeDomainFlags::MULT,
            intern::INTERNED_MULT,
            ChrnClassified::Mult,
            "Mult",
            TypeDomainFlags::NUMERIC_DOMAIN,
        ),
        (
            TypeBoundaryFlags::DIV,
            TypeDomainFlags::DIV,
            intern::INTERNED_DIV,
            ChrnClassified::Div,
            "Div",
            TypeDomainFlags::NUMERIC_DOMAIN,
        ),
    ];

    for (boundary, domain_flag, name_id, classified, name, domain) in cases {
        assert_eq!(boundary.name_id(), Some(name_id.into_tagged::<UTF8Tag>()));
        assert_eq!(boundary.domain(), domain, "{name}");
        assert_eq!(domain_flag.to_fmt(), classified);
        assert_eq!(classified.to_string(), name);
        assert_eq!(boundary.to_fmt_lowest(), classified);
        assert_eq!(boundary.to_fmt_highest(), classified);
        assert_eq!(boundary.to_fmt_vec(), vec![classified]);
    }
}
