#[cfg(feature = "ipnet-2")]
macro_rules! ipnet_interop {
    ($frost:ident, $external:ident) => {
        impl TryFrom<ipnet::$external> for super::$frost {
            type Error = super::PrefixError;

            fn try_from(value: ipnet::$external) -> Result<Self, Self::Error> {
                Self::new(value.addr(), value.prefix_len())
            }
        }

        impl super::$frost {
            /// Converts an IP network, explicitly masking any host bits.
            #[must_use]
            pub fn from_ipnet_masked(value: ipnet::$external) -> Self {
                Self::new_masked(value.addr(), value.prefix_len())
                    .expect("ipnet validates the prefix length")
            }
        }

        impl From<super::$frost> for ipnet::$external {
            fn from(value: super::$frost) -> Self {
                use super::BitPrefix as _;
                Self::new_assert(value.network(), value.prefix_len())
            }
        }
    };
}

#[cfg(feature = "ipnet-2")]
ipnet_interop!(Ipv4Net, Ipv4Net);
#[cfg(feature = "ipnet-2")]
ipnet_interop!(Ipv6Net, Ipv6Net);

#[cfg(feature = "cidr-0_3")]
macro_rules! cidr_interop {
    ($frost:ident, $external:ident) => {
        impl From<cidr::$external> for super::$frost {
            fn from(value: cidr::$external) -> Self {
                Self::new(value.first_address(), value.network_length())
                    .expect("cidr guarantees a canonical network")
            }
        }

        impl From<super::$frost> for cidr::$external {
            fn from(value: super::$frost) -> Self {
                use super::BitPrefix as _;
                Self::new(value.network(), value.prefix_len())
                    .expect("Frost guarantees a canonical network")
            }
        }
    };
}

#[cfg(feature = "cidr-0_3")]
cidr_interop!(Ipv4Net, Ipv4Cidr);
#[cfg(feature = "cidr-0_3")]
cidr_interop!(Ipv6Net, Ipv6Cidr);
