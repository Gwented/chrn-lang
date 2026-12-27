pub(super) struct ParserState {
    flags: u16,
}

// Could reduce duplication by manually enforcing setting it from the outside but im scared
impl ParserState {
    // Neutral states
    pub(super) const FLAG_DEFAULT: ParserState = Self::new(1 << 0);
    const FLAG_BIND: ParserState = Self::new(1 << 1);
    const FLAG_ALIAS: ParserState = Self::new(1 << 2);
    // Sections
    const FLAG_FRONT: ParserState = Self::new(1 << 3);
    const FLAG_NEST: ParserState = Self::new(1 << 4);
    const FLAG_COMPLEX: ParserState = Self::new(1 << 5);
    const FLAG_OVERRIDE: ParserState = Self::new(1 << 6);

    const FLAG_NEUTRAL: ParserState =
        Self::new(Self::FLAG_DEFAULT.flags | Self::FLAG_BIND.flags | Self::FLAG_ALIAS.flags);

    const fn new(flags: u16) -> Self {
        Self { flags }
    }

    //WARN: Not sure if this is needed since sections already enforce only sections are next
    // It actually doesn't matter if it's neutral or not besides visually from what I can tell
    // May remove.
    pub(super) fn is_neutral(&self) -> bool {
        // Check that every set flag belongs to the neutral set.
        (self.flags | Self::FLAG_NEUTRAL.flags) == Self::FLAG_NEUTRAL.flags
    }

    // Is this elixer?
    pub(super) fn flip_bind(&mut self) {
        self.flags |= Self::FLAG_BIND.flags;
    }

    pub(super) fn has_bind(&self) -> bool {
        (self.flags & Self::FLAG_BIND.flags) != 0
    }

    pub(super) fn flip_alias(&mut self) {
        self.flags |= Self::FLAG_ALIAS.flags;
    }

    pub(super) fn has_alias(&self) -> bool {
        (self.flags & Self::FLAG_ALIAS.flags) != 0
    }

    pub(super) fn flip_front(&mut self) {
        self.flags |= Self::FLAG_FRONT.flags;
    }

    pub(super) fn has_front(&self) -> bool {
        (self.flags & Self::FLAG_FRONT.flags) != 0
    }

    pub(super) fn flip_nest(&mut self) {
        self.flags |= Self::FLAG_NEST.flags;
    }

    pub(super) fn has_nest(&self) -> bool {
        (self.flags & Self::FLAG_NEST.flags) != 0
    }

    pub(super) fn flip_complex(&mut self) {
        self.flags |= Self::FLAG_COMPLEX.flags;
    }

    pub(super) fn has_complex(&self) -> bool {
        (self.flags & Self::FLAG_COMPLEX.flags) != 0
    }

    pub(super) fn flip_override(&mut self) {
        self.flags |= Self::FLAG_OVERRIDE.flags;
    }

    pub(super) fn has_override(&self) -> bool {
        (self.flags & Self::FLAG_OVERRIDE.flags) != 0
    }
}
