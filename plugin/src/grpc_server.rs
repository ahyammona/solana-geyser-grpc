use std::collections::HashSet;
use std::pin::Pin;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tonic::{Request, Response, Status};

pub mod proto {
    tonic::include_proto!("geyser");
}

use proto::{
    geyser_stream_server::{GeyserStream, GeyserStreamServer},
    GeyserEvent, SubscribeRequest,
};

pub type UpdateSender = broadcast::Sender<GeyserEvent>;

type ResponseStream = Pin<Box<dyn tokio_stream::Stream<Item = Result<GeyserEvent, Status>> + Send + 'static>>;

#[derive(Debug)]
pub struct GeyserService {
    pub tx: UpdateSender,
}

#[tonic::async_trait]
impl GeyserStream for GeyserService {
    type SubscribeStream = ResponseStream;

    async fn subscribe(
        &self,
        request: Request<SubscribeRequest>,
    ) -> Result<Response<Self::SubscribeStream>, Status> {
        let req = request.into_inner();
        let program_filter: HashSet<String> = req.program_filter.into_iter().collect();
        let want_hotspot     = req.want_hotspot;
        let want_slot_health = req.want_slot_health;
        let want_accounts    = req.want_accounts;

        let rx = self.tx.subscribe();
        let stream = BroadcastStream::new(rx).filter_map(move |result| {
            let event = match result {
                Ok(e)  => e,
                Err(_) => return None,
            };

            use proto::geyser_event::Payload;
            match &event.payload {
                Some(Payload::Account(a)) => {
                    if !want_accounts { return None; }
                    if !program_filter.is_empty() && !program_filter.contains(&a.owner) {
                        return None;
                    }
                }
                Some(Payload::Hotspot(_))    => { if !want_hotspot      { return None; } }
                Some(Payload::SlotHealth(_)) => { if !want_slot_health  { return None; } }
                None => return None,
            }

            Some(Ok(event))
        });

        Ok(Response::new(Box::pin(stream)))
    }
}

pub fn make_server(tx: UpdateSender) -> GeyserStreamServer<GeyserService> {
    GeyserStreamServer::new(GeyserService { tx })
}