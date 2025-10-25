//! Host driver for USB MIDI input devices
//! Note this just returns raw MIDI packets, you'll have to decode them yourself.

use super::{EnumerationInfo, HandlerEvent, RegisterError, UsbHostHandler};
use crate::driver::host::{channel, HostError, UsbChannel, UsbHostDriver};
use crate::driver::{Direction, EndpointInfo, EndpointType};
use crate::host::descriptor::{InterfaceDescriptor, USBDescriptor, DEFAULT_MAX_DESCRIPTOR_SIZE};
use crate::host::ControlChannelExt;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct MidiPacket {
    /// MIDI packet data: Cable Number + Code Index Number, followed by MIDI bytes
    pub data: [u8; 4],
}

impl MidiPacket {
    pub fn from_bytes(bytes: &[u8; 4]) -> Self {
        Self { data: *bytes }
    }
}

#[derive(Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MidiEvent {
    MidiPacket(MidiPacket),
}

/// Host side driver for USB MIDI input devices
pub struct MidiHandler<H: UsbHostDriver> {
    bulk_channel: H::Channel<channel::Bulk, channel::In>,
    control_channel: H::Channel<channel::Control, channel::InOut>,
}

impl<H: UsbHostDriver> UsbHostHandler for MidiHandler<H> {
    type PollEvent = MidiEvent;
    type Driver = H;

    fn static_spec() -> super::StaticHandlerSpec {
        super::StaticHandlerSpec { device_filter: None }
    }

    async fn try_register(bus: &H, enum_info: &EnumerationInfo) -> Result<Self, RegisterError> {
        let mut control_channel = bus.alloc_channel::<channel::Control, channel::InOut>(
            enum_info.device_address,
            &EndpointInfo::new(
                0.into(),
                EndpointType::Control,
                (enum_info.device_desc.max_packet_size0 as u16).min(enum_info.speed.max_packet_size()),
            ),
            enum_info.ls_over_fs,
        )?;

        let mut cfg_desc_buf = [0u8; DEFAULT_MAX_DESCRIPTOR_SIZE];
        let configuration = enum_info
            .active_config_or_set_default(&mut control_channel, &mut cfg_desc_buf)
            .await?;

        let iface = configuration
            .iter_interface()
            .find(|v| {
                matches!(
                    v,
                    InterfaceDescriptor {
                        interface_class: 0x01,
                        interface_subclass: 0x03,
                        interface_protocol: 0x00,
                        ..
                    }
                )
            })
            .ok_or(RegisterError::NoSupportedInterface)?;

        debug!("Interface: {:?}", iface);

let bulk_ep = iface
    .iter_endpoints()
    .find(|v| v.ep_type() == EndpointType::Bulk && v.ep_dir() == Direction::In)
    .ok_or(RegisterError::NoSupportedInterface)?;

        configuration.set_configuration(&mut control_channel).await?;

        let bulk_channel = bus.alloc_channel::<channel::Bulk, channel::In>(
            enum_info.device_address,
            &bulk_ep.into(),
            enum_info.ls_over_fs,
        )?;

        Ok(MidiHandler {
            bulk_channel,
            control_channel,
        })
    }

    async fn wait_for_event(&mut self) -> Result<HandlerEvent<Self::PollEvent>, HostError> {
        let mut buffer = [0u8; 4];

        debug!("[midi]: Requesting bulk IN");
        self.bulk_channel.request_in(&mut buffer[..]).await?;
        debug!("[midi]: Got MIDI packet {:?}", buffer);

        Ok(HandlerEvent::HandlerEvent(MidiEvent::MidiPacket(
            MidiPacket::from_bytes(&buffer),
        )))
    }
}
