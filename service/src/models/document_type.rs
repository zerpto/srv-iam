use zerpto_proto::iam::v1::DocumentType as ProtoDocumentType;

/// A kind of document that can need approval. The strings are the REST and
/// event names; the gRPC enum is the same list in upper case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentType {
    PurchaseOrder,
    ApInvoice,
    ApPayment,
}

impl DocumentType {
    pub const ALL: [Self; 3] = [Self::PurchaseOrder, Self::ApInvoice, Self::ApPayment];

    /// The name stored in the database, used by REST and events.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PurchaseOrder => "purchase_order",
            Self::ApInvoice => "ap_invoice",
            Self::ApPayment => "ap_payment",
        }
    }

    /// Reads a REST or stored name. `None` for an unknown one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    /// Reads the gRPC enum number. `None` for unspecified or an unknown value.
    #[must_use]
    pub fn from_proto(value: i32) -> Option<Self> {
        match ProtoDocumentType::try_from(value).ok()? {
            ProtoDocumentType::PurchaseOrder => Some(Self::PurchaseOrder),
            ProtoDocumentType::ApInvoice => Some(Self::ApInvoice),
            ProtoDocumentType::ApPayment => Some(Self::ApPayment),
            ProtoDocumentType::Unspecified => None,
        }
    }
}
