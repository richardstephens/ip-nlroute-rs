use clap::{Args, Subcommand};
use ip_nlroute::NetlinkRouteHandle;
use ip_nlroute::route::add::RouteAddRequest;
use ip_nlroute::route::delete::RouteDeleteRequest;
use ip_nlroute::route::flush::RouteFlushRequest;
use ip_nlroute::route::get::RouteGetRequest;
use std::net::Ipv4Addr;

#[derive(Args, Debug)]
pub struct RouteArgs {
    #[clap(subcommand)]
    sc: Option<RouteSubcommand>,
}

#[derive(Subcommand, Debug)]
pub enum RouteSubcommand {
    Show(RouteShowArgs),
    AddDefault(RouteAddDefaultArgs),
    DelDefault(RouteDelDefaultArgs),
    Flush(RouteFlushArgs),
}

#[derive(Args, Debug, Default)]
pub struct RouteShowArgs {
    #[clap(long)]
    ifname: Option<String>,
    #[clap(long)]
    to_match: Option<Ipv4Addr>,
    #[clap(long)]
    exclude_multipath: bool,
}

pub fn route_main(args: RouteArgs) -> anyhow::Result<()> {
    match args.sc {
        None => route_show(RouteShowArgs::default()),
        Some(RouteSubcommand::Show(args)) => route_show(args),
        Some(RouteSubcommand::AddDefault(args)) => route_add_default(args),
        Some(RouteSubcommand::DelDefault(args)) => route_del_default(args),
        Some(RouteSubcommand::Flush(args)) => route_flush(args),
    }
}

fn route_show(show_args: RouteShowArgs) -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;
    let mut req = match show_args.ifname.as_deref() {
        Some(ifname) => RouteGetRequest::for_ifname(ifname)?,
        None => RouteGetRequest::new(),
    };
    if let Some(addr) = show_args.to_match {
        req = req.to_match(addr);
    }
    if show_args.exclude_multipath {
        req = req.include_multipath(false);
    }
    let response = req.send(&mut nl)?;

    println!("{:#?}", response.routes);

    Ok(())
}

/// Delete matching default routes that egress through an interface.
#[derive(Args, Debug)]
pub struct RouteDelDefaultArgs {
    #[clap(long)]
    ifname: String,
    /// Match only routes using this gateway.
    #[clap(long)]
    gateway: Option<Ipv4Addr>,
    /// Match only routes with this metric (0 matches routes with no explicit metric).
    #[clap(long)]
    metric: Option<u32>,
}

fn route_del_default(del_args: RouteDelDefaultArgs) -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;
    let response = RouteGetRequest::for_ifname(&del_args.ifname)?
        .include_multipath(false)
        .send(&mut nl)?;

    let matching = response.routes.iter().filter(|route| {
        route.is_default()
            && del_args.gateway.is_none_or(|g| route.gateway == Some(g))
            && del_args
                .metric
                .is_none_or(|m| route.metric.unwrap_or(0) == m)
    });
    for route in matching {
        RouteDeleteRequest::for_route(route)?.send(&mut nl)?;
        println!("deleted {:#?}", route);
    }

    Ok(())
}

#[derive(Args, Debug)]
pub struct RouteAddDefaultArgs {
    #[clap(long)]
    ifname: String,
    #[clap(long)]
    gateway: Ipv4Addr,
    #[clap(long)]
    metric: Option<u32>,
}

fn route_add_default(add_args: RouteAddDefaultArgs) -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;
    let mut req = RouteAddRequest::default_route()
        .gateway(add_args.gateway)
        .oif_ifname(&add_args.ifname)?;
    if let Some(metric) = add_args.metric {
        req = req.metric(metric);
    }
    let response = req.send(&mut nl)?;
    println!("{:#?}", response);
    Ok(())
}

#[derive(Args, Debug)]
pub struct RouteFlushArgs {
    #[clap(long)]
    ifname: String,
}

fn route_flush(flush_args: RouteFlushArgs) -> anyhow::Result<()> {
    let mut nl = NetlinkRouteHandle::open()?;
    let response = RouteFlushRequest::for_ifname(&flush_args.ifname)?.send(&mut nl)?;
    println!("{:#?}", response);
    Ok(())
}
